//! A direct OpenAI-compatible endpoint: OpenAI itself or any server with the same API
//! (OpenRouter, vLLM, LM Studio, a company gateway), configured by base URL and key.
//!
//! Turns run through Lumen's own agent loop, so tools and approvals work as with the gateway.

use std::time::Duration;

use serde_json::Value;

use crate::discovery::{Catalog, CliModel};
use crate::http::{new_agent, read_body_text};
use crate::types::{ChatRequest, Effort, ModelSpec};

pub(crate) const PROVIDER_ID: &str = "openai";
const LABEL: &str = "OpenAI-compatible";
const MAX_LIST_BYTES: u64 = 4 * 1024 * 1024;
const LIST_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_MODELS: usize = 200;

/// Where the endpoint is and what it needs.
#[derive(Clone)]
pub(crate) struct Endpoint {
    pub(crate) base: String,
    pub(crate) keys: Vec<String>,
    /// A base URL was configured (a local server may need no key).
    pub(crate) custom_base: bool,
}

impl std::fmt::Debug for Endpoint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Endpoint")
            .field("base", &self.base)
            .field("keys", &self.keys.len())
            .finish()
    }
}

impl Endpoint {
    /// Whether requests can be sent at all.
    pub(crate) fn connected(&self) -> bool {
        !self.keys.is_empty() || self.custom_base
    }
}

/// `medium` is the endpoint's own default, so no `reasoning_effort` is sent for it: most models
/// reject the field.
pub(crate) fn reasoning_effort(request: &ChatRequest) -> Option<&'static str> {
    (request.provider != PROVIDER_ID || request.effort != Effort::Medium)
        .then(|| request.effort.as_str())
}

fn spec(id: &str, label: &str) -> ModelSpec {
    ModelSpec {
        provider: PROVIDER_ID.to_string(),
        provider_label: LABEL.to_string(),
        id: id.to_string(),
        label: label.to_string(),
        efforts: Effort::for_provider(PROVIDER_ID),
        available: true,
        note: String::new(),
        agentic: true,
    }
}

/// The configured model list, else what `GET /models` answered at the last refresh.
pub(crate) fn models(
    endpoint: &Endpoint,
    configured: Option<Vec<(String, String)>>,
    catalog: &Catalog,
) -> Vec<ModelSpec> {
    if !endpoint.connected() {
        return Vec::new();
    }
    match configured {
        Some(list) if !list.is_empty() => list.iter().map(|(id, label)| spec(id, label)).collect(),
        _ => catalog
            .models(PROVIDER_ID)
            .iter()
            .map(|model| spec(&model.id, &model.label))
            .collect(),
    }
}

/// `GET {base}/models`. An empty key is sent as no credential at all.
pub(crate) fn fetch_models(base: &str, key: &str) -> Option<Vec<CliModel>> {
    let agent = new_agent(|config| config.timeout_global(Some(LIST_TIMEOUT)));
    let mut request = agent.get(format!("{}/models", base.trim_end_matches('/')));
    if !key.is_empty() {
        request = request.header("Authorization", &format!("Bearer {key}"));
    }
    let mut response = request.call().ok()?;
    if !response.status().is_success() {
        return None;
    }
    let text = read_body_text(&mut response, MAX_LIST_BYTES).ok()?;
    parse_models(&serde_json::from_str(&text).ok()?)
}

pub(crate) fn parse_models(value: &Value) -> Option<Vec<CliModel>> {
    let mut models: Vec<CliModel> = value
        .get("data")?
        .as_array()?
        .iter()
        .filter_map(|model| model.get("id").and_then(Value::as_str))
        .filter(|id| crate::discovery::is_model_id(id))
        // Embedding, speech and image endpoints do not chat.
        .filter(|id| {
            ![
                "embedding",
                "whisper",
                "tts",
                "dall-e",
                "moderation",
                "transcribe",
            ]
            .iter()
            .any(|kind| id.contains(kind))
        })
        .map(|id| CliModel {
            id: id.to_string(),
            label: id.to_string(),
            efforts: Vec::new(),
        })
        .collect();
    models.sort_by(|a, b| a.id.cmp(&b.id));
    models.dedup_by(|a, b| a.id == b.id);
    models.truncate(MAX_MODELS);
    (!models.is_empty()).then_some(models)
}

/// The endpoint from the environment, the provider config and `~/.omp/agent/.env`.
pub(crate) fn endpoint() -> Endpoint {
    let (base, custom_base) = crate::config::openai_base();
    Endpoint {
        keys: crate::config::openai_chat_keys(custom_base),
        base,
        custom_base,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_model_list_is_sorted_and_keeps_chat_models() {
        let reply = json!({"data": [
            {"id": "gpt-x"}, {"id": "text-embedding-3"}, {"id": "a/b:c"}, {"id": "gpt-x"},
            {"id": "whisper-1"}
        ]});
        let ids: Vec<String> = parse_models(&reply)
            .unwrap()
            .into_iter()
            .map(|model| model.id)
            .collect();
        assert_eq!(ids, ["a/b:c", "gpt-x"]);
        assert!(parse_models(&json!({"data": []})).is_none());
    }

    #[test]
    fn a_keyless_custom_server_is_connected_but_bare_openai_is_not() {
        let mut endpoint = Endpoint {
            base: "http://127.0.0.1:1234/v1".to_string(),
            keys: Vec::new(),
            custom_base: true,
        };
        assert!(endpoint.connected());
        endpoint.custom_base = false;
        assert!(!endpoint.connected());
        assert!(models(&endpoint, None, &Catalog::default()).is_empty());
    }
}
