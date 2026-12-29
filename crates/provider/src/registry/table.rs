//! The provider table: one row per provider id, holding everything the crate decides by id.
//!
//! Registry, policy, privacy list, effort levels, token counting and transcription read this
//! table, so a new provider is its own module plus one row here
//! (see [how to extend](../../../../docs/architecture/extending.md)).
//!
//! The set is closed and lives in this crate, so it is a static table of function pointers and not
//! a public trait: nothing outside can implement or see a row.

use lumen_common::secrets::Secret;

use super::{EmitState, ProviderRegistry, acp_models};
use crate::discovery::Catalog;
use crate::model_table::ModelFamily;
use crate::tokens::TokenError;
use crate::types::{ChatRequest, Effort, ModelSpec, ProviderError, Role};
use crate::{
    anthropic, claude, codex, config, gemini, native, ollama, openai_compat, tokens::remote,
};

const OPENGATEWAY: &str = "opengateway";
const NATIVE: &str = "lumen-native";
/// Prefix of the ids of the installed ACP agents. A row id ending in `-` matches by prefix.
const ACP_PREFIX: &str = "acp-";

/// Where a provider's requests go, for the administrator's base-URL rule.
#[derive(Clone, Copy)]
pub(crate) enum Endpoint {
    /// Every configured OpenGateway base.
    Gateway,
    /// One base URL Lumen reads from its own configuration; a blocked one hides the models.
    Configured(fn(&ProviderRegistry) -> &str),
    /// The base a CLI reads from this variable in the environment Lumen hands it.
    CliEnv(&'static str),
    /// Chosen by the program itself.
    None,
}

/// Which built-in tool definitions a turn of the provider sends.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum BuiltinTools {
    /// Lumen's agent loop.
    Native,
    /// Lumen's tools without that loop, plus the question tools.
    Direct,
    /// None of Lumen's.
    None,
}

/// Where dictation goes when the provider is the active one.
#[derive(Clone, Copy)]
pub(crate) enum Transcription {
    /// The first OpenGateway base.
    Gateway,
    /// `OPENAI_BASE_URL`, or api.openai.com.
    OpenAi,
    /// The API has no OpenAI-compatible transcription: the gateway when it has a key.
    Unsupported,
}

/// One row of the privacy list: name, address, whether it is in use.
pub(crate) type NetworkEntry = (&'static str, String, bool);

type Privacy = (u8, fn(&ProviderRegistry, &mut Vec<NetworkEntry>));
type Models = fn(&ProviderRegistry, &Catalog, &[ModelSpec]) -> Vec<ModelSpec>;
type Send = fn(&ProviderRegistry, &ChatRequest, &mut EmitState<'_>) -> Result<(), ProviderError>;
type CountTokens =
    fn(&ureq::Agent, &str, &str, &str, &str, &[(Role, String)]) -> Result<usize, TokenError>;

pub(crate) struct Provider {
    /// The id in model specs and requests, or an id prefix ending in `-`.
    pub(crate) id: &'static str,
    /// An agent CLI that runs its own tools: the workspace gates and protected files go around it.
    pub(crate) runs_own_tools: bool,
    /// Takes the workspace gates through its own hook protocol.
    pub(crate) gates_by_hook: bool,
    /// The user may add a model id of their own.
    pub(crate) typed_models: bool,
    /// Models run on this machine, with the smaller default context window.
    pub(crate) local: bool,
    /// Token estimator family when the model id does not say.
    pub(crate) family: Option<ModelFamily>,
    pub(crate) efforts: &'static [Effort],
    pub(crate) tools: BuiltinTools,
    pub(crate) endpoint: Endpoint,
    pub(crate) transcription: Transcription,
    /// The provider's token counting endpoint, used with its first API key.
    pub(crate) count_tokens: Option<CountTokens>,
    /// The rows of the privacy list, and their place in it.
    pub(crate) privacy: Option<Privacy>,
    /// The models it offers; the last argument is what the rows above listed.
    pub(crate) models: Models,
    pub(super) send: Send,
}

impl Provider {
    pub(crate) fn matches(&self, id: &str) -> bool {
        if self.id.ends_with('-') {
            id.starts_with(self.id)
        } else {
            id == self.id
        }
    }
}

/// The row of provider `id`.
pub(crate) fn lookup(id: &str) -> Option<&'static Provider> {
    PROVIDERS.iter().find(|row| row.matches(id))
}

const BASE: Provider = Provider {
    id: "",
    runs_own_tools: false,
    gates_by_hook: false,
    typed_models: true,
    local: false,
    family: None,
    efforts: &Effort::ALL,
    tools: BuiltinTools::None,
    endpoint: Endpoint::None,
    transcription: Transcription::Gateway,
    count_tokens: None,
    privacy: None,
    models: |_, _, _| Vec::new(),
    send: |_, request, _| Err(ProviderError::UnsupportedProvider(request.provider.clone())),
};

const GATEWAY_EFFORTS: &[Effort] = &[
    Effort::Minimal,
    Effort::Low,
    Effort::Medium,
    Effort::High,
    Effort::XHigh,
    Effort::Max,
];

/// Every provider, in the order their models are listed.
pub(crate) static PROVIDERS: &[Provider] = &[
    Provider {
        id: OPENGATEWAY,
        efforts: GATEWAY_EFFORTS,
        endpoint: Endpoint::Gateway,
        privacy: Some((0, |registry, out| {
            let active = !registry.opengateway_keys.is_empty();
            for base in &registry.opengateway_bases {
                out.push(("OpenGateway", base.clone(), active));
            }
        })),
        models: |registry, _, _| gateway_models(!registry.opengateway_keys.is_empty()),
        send: |registry, request, state| registry.send_rotating(request, state, false),
        ..BASE
    },
    Provider {
        id: NATIVE,
        // Mirrors the gateway's ids.
        typed_models: false,
        efforts: GATEWAY_EFFORTS,
        tools: BuiltinTools::Native,
        endpoint: Endpoint::Gateway,
        models: |_, _, listed| {
            let gateway: Vec<ModelSpec> = listed
                .iter()
                .filter(|spec| spec.provider == OPENGATEWAY)
                .cloned()
                .collect();
            native::native_models(&gateway)
        },
        send: |registry, request, state| registry.send_rotating(request, state, true),
        ..BASE
    },
    Provider {
        id: codex::PROVIDER_ID,
        runs_own_tools: true,
        family: Some(ModelFamily::OpenAi),
        efforts: &[
            Effort::Low,
            Effort::Medium,
            Effort::High,
            Effort::XHigh,
            Effort::Ultra,
            Effort::Persistent,
            Effort::Max,
        ],
        endpoint: Endpoint::CliEnv("OPENAI_BASE_URL"),
        privacy: Some((5, |registry, out| {
            if registry.codex_path.is_some() {
                out.push(("Codex CLI", "local process (own account)".to_owned(), true));
            }
        })),
        models: |registry, catalog, _| {
            codex::models(&registry.codex_path, catalog.models(codex::PROVIDER_ID))
        },
        send: |registry, request, state| match &registry.codex_path {
            Some(path) => codex::send_codex(path, request, &mut |event| state.handle(event)),
            None => Err(missing_program(
                request,
                "codex executable not found on PATH",
            )),
        },
        ..BASE
    },
    Provider {
        id: claude::PROVIDER_ID,
        runs_own_tools: true,
        gates_by_hook: true,
        family: Some(ModelFamily::Claude),
        efforts: &[Effort::Low, Effort::Medium, Effort::High, Effort::Max],
        endpoint: Endpoint::CliEnv("ANTHROPIC_BASE_URL"),
        privacy: Some((6, |registry, out| {
            if registry.claude_path.is_some() {
                out.push(("Claude CLI", "local process (own account)".to_owned(), true));
            }
        })),
        models: |registry, catalog, _| {
            claude::models(&registry.claude_path, catalog.models(claude::PROVIDER_ID))
        },
        send: |registry, request, state| match &registry.claude_path {
            Some(path) => claude::send_claude(path, request, &mut |event| state.handle(event)),
            None => Err(missing_program(
                request,
                "claude executable not found on PATH",
            )),
        },
        ..BASE
    },
    Provider {
        id: ACP_PREFIX,
        runs_own_tools: true,
        // The agent chooses its own model.
        typed_models: false,
        efforts: &[Effort::Medium],
        privacy: Some((7, |registry, out| {
            for acp in registry.acp_agents.iter().filter(|a| a.agent.is_some()) {
                let shown = format!("{} ({})", acp.label, acp.command);
                out.push(("ACP agent", shown, true));
            }
        })),
        models: |registry, catalog, _| {
            registry
                .acp_agents
                .iter()
                .filter(|a| a.agent.is_some())
                .flat_map(|a| acp_models(a, catalog))
                .collect()
        },
        send: |registry, request, state| {
            let agent = registry
                .acp_agents
                .iter()
                .find(|acp| acp.provider == request.provider)
                .and_then(|acp| acp.agent.as_ref());
            match agent {
                Some(agent) => crate::agentproto::acp::send_acp(agent, request, &mut |event| {
                    state.handle(event);
                }),
                None => Err(missing_program(request, "ACP agent executable not found")),
            }
        },
        ..BASE
    },
    Provider {
        id: ollama::PROVIDER_ID,
        local: true,
        family: Some(ModelFamily::Llama),
        efforts: &[Effort::Medium],
        endpoint: Endpoint::Configured(|registry| &registry.ollama_base),
        privacy: Some((4, |registry, out| {
            out.push(("Ollama", registry.ollama_base.clone(), true));
        })),
        // Listing asks the server, so a blocked one is not asked at all.
        models: |registry, _, _| {
            let base = &registry.ollama_base;
            let policy = lumen_common::admin_policy::current();
            if policy.check_provider(ollama::PROVIDER_ID).is_ok()
                && policy.check_base_url(base).is_ok()
            {
                ollama::models(base)
            } else {
                Vec::new()
            }
        },
        send: |registry, request, state| {
            ollama::send_ollama(
                &registry.agent,
                &registry.ollama_base,
                request,
                &mut |event| state.handle(event),
            )
        },
        ..BASE
    },
    Provider {
        id: anthropic::PROVIDER_ID,
        tools: BuiltinTools::Direct,
        endpoint: Endpoint::Configured(|registry| &registry.anthropic_base),
        transcription: Transcription::Unsupported,
        count_tokens: Some(remote::count_anthropic_at),
        privacy: Some((1, |registry, out| {
            if !registry.anthropic_keys.is_empty() {
                out.push(("Anthropic API", registry.anthropic_base.clone(), true));
            }
        })),
        models: |_, _, _| anthropic::models(),
        send: |registry, request, state| {
            let key = first_key(&registry.anthropic_keys, anthropic::PROVIDER_ID)?;
            anthropic::send_anthropic_at(
                &registry.stream_agent,
                &registry.anthropic_base,
                key.expose(),
                request,
                &mut |event| state.handle(event),
            )
        },
        ..BASE
    },
    Provider {
        id: gemini::PROVIDER_ID,
        tools: BuiltinTools::Direct,
        endpoint: Endpoint::Configured(|registry| &registry.gemini_base),
        transcription: Transcription::Unsupported,
        count_tokens: Some(remote::count_gemini_at),
        privacy: Some((2, |registry, out| {
            if !registry.gemini_keys.is_empty() {
                out.push(("Gemini API", registry.gemini_base.clone(), true));
            }
        })),
        models: |_, _, _| gemini::models(),
        send: |registry, request, state| {
            let key = first_key(&registry.gemini_keys, gemini::PROVIDER_ID)?;
            gemini::send_gemini_at(
                &registry.stream_agent,
                &registry.gemini_base,
                key.expose(),
                request,
                &mut |event| state.handle(event),
            )
        },
        ..BASE
    },
    Provider {
        id: openai_compat::PROVIDER_ID,
        efforts: &[Effort::Low, Effort::Medium, Effort::High],
        tools: BuiltinTools::Native,
        endpoint: Endpoint::Configured(|registry| &registry.openai.base),
        transcription: Transcription::OpenAi,
        privacy: Some((3, |registry, out| {
            if registry.openai.connected() {
                out.push(("OpenAI-compatible API", registry.openai.base.clone(), true));
            }
        })),
        models: |registry, catalog, _| {
            openai_compat::models(&registry.openai, config::openai_models(), catalog)
        },
        send: ProviderRegistry::send_openai,
        ..BASE
    },
];

fn gateway_models(has_key: bool) -> Vec<ModelSpec> {
    let note = if has_key {
        ""
    } else {
        "OPENGATEWAY_API_KEY not found in environment or ~/.omp/agent/.env"
    };
    config::opengateway_models()
        .into_iter()
        .map(|(id, label)| ModelSpec {
            provider: OPENGATEWAY.to_string(),
            provider_label: "OpenGateway".to_string(),
            id,
            label,
            efforts: GATEWAY_EFFORTS.to_vec(),
            available: has_key,
            note: note.to_string(),
            agentic: false,
        })
        .collect()
}

fn missing_program(request: &ChatRequest, reason: &str) -> ProviderError {
    ProviderError::UnknownModel {
        provider: request.provider.clone(),
        model: request.model.clone(),
        reason: reason.to_string(),
    }
}

fn first_key<'a>(keys: &'a [Secret], provider: &str) -> Result<&'a Secret, ProviderError> {
    keys.first()
        .ok_or_else(|| ProviderError::MissingKey(provider.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The values from before the table existed, written out: a changed row has to change here.
    #[test]
    fn the_table_holds_the_former_ids_order_efforts_endpoints_and_privacy_order() {
        use Effort::{High, Low, Max, Medium, Minimal, Persistent, Ultra, XHigh};
        const GATEWAY: &[Effort] = &[Minimal, Low, Medium, High, XHigh, Max];
        const ALL: &[Effort] = &[Minimal, Low, Medium, High, XHigh, Ultra, Persistent, Max];
        const CODEX: &[Effort] = &[Low, Medium, High, XHigh, Ultra, Persistent, Max];
        let expected: [(&str, &[Effort], &str, Option<u8>); 9] = [
            ("opengateway", GATEWAY, "gateway", Some(0)),
            ("lumen-native", GATEWAY, "gateway", None),
            ("codex-cli", CODEX, "env OPENAI_BASE_URL", Some(5)),
            (
                "claude-cli",
                &[Low, Medium, High, Max],
                "env ANTHROPIC_BASE_URL",
                Some(6),
            ),
            ("acp-", &[Medium], "none", Some(7)),
            ("ollama", &[Medium], "ollama.test", Some(4)),
            ("anthropic", ALL, "anthropic.test", Some(1)),
            ("gemini", ALL, "gemini.test", Some(2)),
            ("openai", &[Low, Medium, High], "openai.test", Some(3)),
        ];
        let dir = lumen_core::testutil::TestDir::with_prefix("lumen-table", "registry");
        let mut registry = ProviderRegistry::discover_in(&dir);
        registry.ollama_base = "ollama.test".to_owned();
        registry.anthropic_base = "anthropic.test".to_owned();
        registry.gemini_base = "gemini.test".to_owned();
        registry.openai.base = "openai.test".to_owned();
        let actual: Vec<_> = PROVIDERS
            .iter()
            .map(|row| {
                let endpoint = match row.endpoint {
                    Endpoint::Gateway => "gateway".to_owned(),
                    Endpoint::Configured(base) => base(&registry).to_owned(),
                    Endpoint::CliEnv(name) => format!("env {name}"),
                    Endpoint::None => "none".to_owned(),
                };
                (
                    row.id,
                    row.efforts,
                    endpoint,
                    row.privacy.map(|(place, _)| place),
                )
            })
            .collect();
        let expected: Vec<_> = expected
            .into_iter()
            .map(|(id, efforts, endpoint, place)| (id, efforts, endpoint.to_owned(), place))
            .collect();
        assert_eq!(actual, expected);
    }

    #[test]
    fn ids_are_unique_and_no_row_shadows_another() {
        for (index, row) in PROVIDERS.iter().enumerate() {
            assert!(!row.id.is_empty());
            for other in &PROVIDERS[index + 1..] {
                assert!(
                    !row.matches(other.id) && !other.matches(row.id),
                    "{} and {} overlap",
                    row.id,
                    other.id
                );
            }
        }
    }

    #[test]
    fn every_row_is_wired() {
        let mut places = Vec::new();
        for row in PROVIDERS {
            let id = if row.id == ACP_PREFIX {
                "acp-x"
            } else {
                row.id
            };
            assert!(lookup(id).is_some_and(|found| found.id == row.id), "{id}");
            assert!(!row.efforts.is_empty(), "{id}");
            // An agent CLI runs its own tools, so Lumen sends it none.
            assert!(
                !row.runs_own_tools || row.tools == BuiltinTools::None,
                "{id}"
            );
            assert!(!row.gates_by_hook || row.runs_own_tools, "{id}");
            // A counting endpoint needs the configured base and key of a direct API.
            if row.count_tokens.is_some() {
                assert!(matches!(row.endpoint, Endpoint::Configured(_)), "{id}");
                assert!(!config::direct_api_base(id).is_empty(), "{id}");
            }
            places.extend(row.privacy.map(|(place, _)| place));
        }
        let count = places.len();
        places.sort_unstable();
        places.dedup();
        assert_eq!(places.len(), count, "two rows share a privacy place");
    }

    #[test]
    fn unknown_ids_have_no_row() {
        for id in ["", "acp", "openai ", "OpenAI", "does-not-exist"] {
            assert!(lookup(id).is_none(), "{id:?}");
        }
    }
}
