use crate::config::gateway::push_unique;
use serde_json::Value;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

/// Settings for a direct HTTP API provider (Anthropic Messages, Gemini generateContent), read
/// from the deployment provider config file section of the same name.
#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct ApiProviderConfig {
    pub base_url: Option<String>,
    pub api_keys: Vec<String>,
    /// `None` when the config does not define `models`; `Some` when it does.
    pub models: Option<Vec<(String, String)>>,
}

impl std::fmt::Debug for ApiProviderConfig {
    /// The keys are secrets: only how many are configured is shown.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ApiProviderConfig")
            .field("base_url", &self.base_url)
            .field("api_keys", &self.api_keys.len())
            .field("models", &self.models)
            .finish()
    }
}

/// Parsed `LUMEN_PROVIDER_CONFIG` JSON document.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ProviderConfig {
    pub opengateway: ApiProviderConfig,
    pub anthropic: ApiProviderConfig,
    pub gemini: ApiProviderConfig,
    pub openai: ApiProviderConfig,
    pub ollama: ApiProviderConfig,
}

fn parse_api_section(value: &Value, name: &str) -> ApiProviderConfig {
    let mut parsed = ApiProviderConfig::default();
    let Some(section) = value.get(name).and_then(Value::as_object) else {
        return parsed;
    };
    if let Some(base) = section.get("base_url").and_then(Value::as_str) {
        let trimmed = base.trim().trim_end_matches('/');
        if !trimmed.is_empty() {
            parsed.base_url = Some(trimmed.to_string());
        }
    }
    if let Some(key) = section.get("api_key").and_then(Value::as_str) {
        let trimmed = key.trim();
        if !trimmed.is_empty() && !parsed.api_keys.iter().any(|existing| existing == trimmed) {
            parsed.api_keys.push(trimmed.to_string());
        }
    }
    if let Some(keys) = section.get("api_keys").and_then(Value::as_array) {
        for key in keys {
            if let Some(raw) = key.as_str() {
                push_unique(&mut parsed.api_keys, raw.trim());
            }
        }
    }
    if let Some(models) = section.get("models").and_then(Value::as_array) {
        let mut entries: Vec<(String, String)> = Vec::new();
        for entry in models {
            let Some(id) = entry
                .get("id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|id| !id.is_empty())
            else {
                continue;
            };
            let label = entry
                .get("name")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|name| !name.is_empty());
            entries.push((id.to_string(), label.unwrap_or(id).to_string()));
        }
        parsed.models = Some(entries);
    }
    parsed
}

/// Parse provider config JSON. Missing or malformed fields are ignored.
pub(crate) fn parse_provider_config(content: &str) -> ProviderConfig {
    let Ok(value) = serde_json::from_str::<Value>(content) else {
        return ProviderConfig::default();
    };
    ProviderConfig {
        opengateway: parse_api_section(&value, "opengateway"),
        anthropic: parse_api_section(&value, "anthropic"),
        gemini: parse_api_section(&value, "gemini"),
        openai: parse_api_section(&value, "openai"),
        ollama: parse_api_section(&value, "ollama"),
    }
}

/// Read and parse `LUMEN_PROVIDER_CONFIG` JSON. Missing or invalid files yield defaults.
pub(crate) fn read_provider_config(path: &Path) -> ProviderConfig {
    fs::read_to_string(path)
        .map(|content| parse_provider_config(&content))
        .unwrap_or_default()
}

/// `LUMEN_PROVIDER_CONFIG`, else `provider.json` in the data directory (what Settings writes).
pub(crate) fn provider_config_path_for(explicit: Option<PathBuf>, data_dir: &Path) -> PathBuf {
    explicit.unwrap_or_else(|| data_dir.join("provider.json"))
}

/// The provider config, or defaults when the file is absent or unreadable.
pub(crate) fn provider_config() -> ProviderConfig {
    let explicit = env::var_os("LUMEN_PROVIDER_CONFIG")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);
    read_provider_config(&provider_config_path_for(
        explicit,
        &super::paths::lumen_data_dir(),
    ))
}
