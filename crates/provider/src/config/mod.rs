//! Portable provider configuration discovery.
//!
//! Deployment environment variables:
//! - `LUMEN_PROVIDER_CONFIG`: path to a JSON provider config file.
//! - `LUMEN_MODELS_FILE`: explicit path to `models.yml`.
//! - `XDG_CONFIG_HOME`: optional base for `lumen/models.yml`.
//! - `LUMEN_OPENGATEWAY_BASE_URL`: primary OpenGateway base URL.
//! - `LUMEN_OPENGATEWAY_FALLBACK_URLS`: comma/newline/semicolon fallback URLs.
//! - `OPENGATEWAY_API_KEYS`: comma/newline/semicolon separated API keys.
//! - `OPENGATEWAY_API_KEY`: single API key.
//! - `LUMEN_PROVIDER_RETRY_BASE_MS`: retry backoff base override for tests.
//! - `ANTHROPIC_API_KEYS` / `ANTHROPIC_API_KEY` and `LUMEN_ANTHROPIC_BASE_URL`: Anthropic Messages provider.
//! - `GEMINI_API_KEYS` / `GEMINI_API_KEY` and `LUMEN_GEMINI_BASE_URL`: Gemini generateContent provider.
//! - `OPENAI_API_KEYS` / `OPENAI_API_KEY` and `LUMEN_OPENAI_BASE_URL` / `OPENAI_BASE_URL`:
//!   OpenAI-compatible provider.
//! - `OLLAMA_HOST`: the Ollama server.
//! - Provider config file (`LUMEN_PROVIDER_CONFIG`, else `<data dir>/provider.json`) sections
//!   `anthropic`, `gemini`, `openai` and `ollama` (`base_url`, `api_key(s)`, `models`).

/// Environment variable overriding Lumen's data directory.
pub(crate) const LUMEN_HOME_ENV: &str = "LUMEN_HOME";
/// Legacy environment variable honoured when `LUMEN_HOME` is unset.
pub(crate) const HEARTH_LUMEN_HOME_ENV: &str = "HEARTH_LUMEN_HOME";

mod gateway;
mod models_yml;
mod paths;
mod provider_config;
mod text;

#[cfg(test)]
mod tests;

pub(crate) use gateway::{
    DEFAULT_ANTHROPIC_BASE, default_direct_models, direct_api_base, direct_api_keys,
    direct_api_models, ollama_base, openai_base, openai_chat_keys, openai_keys, openai_models,
    opengateway_bases, opengateway_keys,
};
pub(crate) use lumen_common::proc::find_program as find_on_path;
pub(crate) use models_yml::opengateway_models;
#[cfg(any(test, feature = "test-support"))]
pub use paths::use_data_dir_for_tests;
pub use paths::{DataDirEnv, lumen_data_dir, lumen_data_dir_for};
pub(crate) use text::{
    DETAIL_TEXT_CHARS, ERROR_TEXT_CHARS, STDERR_TEXT_BYTES, build_prompt, slash_command,
    truncate_bytes, truncate_chars,
};

#[cfg(test)]
pub(crate) use gateway::normalize_ollama_host;
#[cfg(test)]
pub(crate) use models_yml::parse_models_yml;
#[cfg(test)]
pub(crate) use provider_config::provider_config_path_for;
