use crate::config::gateway::push_unique;
use serde_json::Value;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

/// OpenGateway settings from the deployment provider config file.
#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct OpenGatewayConfig {
    pub base_url: Option<String>,
    pub api_keys: Vec<String>,
    /// `None` when the config does not define `models`; `Some` when it does.
    pub models: Option<Vec<(String, String)>>,
}

impl std::fmt::Debug for OpenGatewayConfig {
    /// The keys are secrets: only how many are configured is shown.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OpenGatewayConfig")
            .field("base_url", &self.base_url)
            .field("api_keys", &self.api_keys.len())
            .field("models", &self.models)
            .finish()
    }
}

/// Parsed `LUMEN_PROVIDER_CONFIG` JSON document.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ProviderConfig {
    pub opengateway: OpenGatewayConfig,
}

/// Parse provider config JSON. Missing or malformed fields are ignored.
pub(crate) fn parse_provider_config(content: &str) -> ProviderConfig {
    let mut config = ProviderConfig::default();
    let Ok(value) = serde_json::from_str::<Value>(content) else {
        return config;
    };
    let Some(opengateway) = value.get("opengateway").and_then(Value::as_object) else {
        return config;
    };
    if let Some(base) = opengateway.get("base_url").and_then(Value::as_str) {
        let trimmed = base.trim().trim_end_matches('/');
        if !trimmed.is_empty() {
            config.opengateway.base_url = Some(trimmed.to_string());
        }
    }
    if let Some(keys) = opengateway.get("api_keys").and_then(Value::as_array) {
        for key in keys {
            if let Some(raw) = key.as_str() {
                push_unique(&mut config.opengateway.api_keys, raw.trim());
            }
        }
    }
    if let Some(models) = opengateway.get("models").and_then(Value::as_array) {
        let mut parsed: Vec<(String, String)> = Vec::new();
        for entry in models {
            let Some(id) = entry
                .get("id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|id| !id.is_empty())
            else {
                continue;
            };
            let name = entry
                .get("name")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|name| !name.is_empty());
            parsed.push((id.to_string(), name.unwrap_or(id).to_string()));
        }
        config.opengateway.models = Some(parsed);
    }
    config
}

/// Read and parse `LUMEN_PROVIDER_CONFIG` JSON. Missing or invalid files yield defaults.
pub(crate) fn read_provider_config(path: &Path) -> ProviderConfig {
    fs::read_to_string(path)
        .map(|content| parse_provider_config(&content))
        .unwrap_or_default()
}

fn provider_config_path() -> Option<PathBuf> {
    env::var_os("LUMEN_PROVIDER_CONFIG")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

/// Provider config from `LUMEN_PROVIDER_CONFIG`, or defaults when unset/unreadable.
pub(crate) fn provider_config() -> ProviderConfig {
    provider_config_path()
        .map(|path| read_provider_config(&path))
        .unwrap_or_default()
}
