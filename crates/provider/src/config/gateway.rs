use crate::config::models_yml::clean_scalar;
use crate::config::paths::omp_agent_dir;
use crate::config::provider_config::provider_config;
use std::collections::HashMap;
use std::env;
use std::fs;

pub(crate) const DEFAULT_OPENGATEWAY_BASE: &str = "https://apis.opengateway.ai/v1";
/// Default Anthropic Messages API base.
pub(crate) const DEFAULT_ANTHROPIC_BASE: &str = "https://api.anthropic.com";
/// Default Gemini generateContent API base.
pub(crate) const DEFAULT_GEMINI_BASE: &str = "https://generativelanguage.googleapis.com";
const ANTHROPIC_KEYS_ENV: &str = "ANTHROPIC_API_KEYS";
const ANTHROPIC_KEY_ENV: &str = "ANTHROPIC_API_KEY";
const ANTHROPIC_BASE_ENV: &str = "LUMEN_ANTHROPIC_BASE_URL";
const GEMINI_KEYS_ENV: &str = "GEMINI_API_KEYS";
const GEMINI_KEY_ENV: &str = "GEMINI_API_KEY";
const GEMINI_BASE_ENV: &str = "LUMEN_GEMINI_BASE_URL";
/// Comma/semicolon/newline separated OpenGateway API keys.
const API_KEYS_ENV: &str = "OPENGATEWAY_API_KEYS";
/// Single OpenGateway API key.
const API_KEY_ENV: &str = "OPENGATEWAY_API_KEY";
/// Environment override for the primary OpenGateway base URL.
const BASE_URL_ENV: &str = "LUMEN_OPENGATEWAY_BASE_URL";
/// Environment override for comma/newline/semicolon separated fallback base URLs.
const FALLBACK_URLS_ENV: &str = "LUMEN_OPENGATEWAY_FALLBACK_URLS";

pub(crate) fn parse_dotenv(content: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for raw in content.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line).trim();
        if let Some((key, value)) = line.split_once('=') {
            let key = key.trim();
            if key.is_empty() {
                continue;
            }
            let value = clean_scalar(value);
            map.insert(key.to_string(), value);
        }
    }
    map
}

/// Split a key list on commas, semicolons, or newlines.
pub(crate) fn parse_key_list(raw: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for part in raw.split([',', ';', '\n', '\r']) {
        push_unique(&mut out, part.trim());
    }
    out
}

pub(super) fn push_unique(out: &mut Vec<String>, value: &str) {
    if value.is_empty() || out.iter().any(|existing| existing == value) {
        return;
    }
    out.push(value.to_string());
}

fn env_key_sources_for(many: &str, single: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if let Ok(raw) = env::var(many) {
        for key in parse_key_list(&raw) {
            push_unique(&mut out, &key);
        }
    }
    if let Ok(raw) = env::var(single) {
        push_unique(&mut out, raw.trim());
    }
    out
}

fn dotenv_key_sources_for(many: &str, single: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if let Some(dir) = omp_agent_dir()
        && let Ok(content) = fs::read_to_string(dir.join(".env"))
    {
        let map = parse_dotenv(&content);
        if let Some(raw) = map.get(many) {
            for key in parse_key_list(raw) {
                push_unique(&mut out, &key);
            }
        }
        if let Some(raw) = map.get(single) {
            push_unique(&mut out, raw.trim());
        }
    }
    out
}

fn env_key_sources() -> Vec<String> {
    env_key_sources_for(API_KEYS_ENV, API_KEY_ENV)
}

fn dotenv_key_sources() -> Vec<String> {
    dotenv_key_sources_for(API_KEYS_ENV, API_KEY_ENV)
}

/// Replace `secret:<account>` references in config keys by the stored values; references that do not
/// resolve are dropped. The secret store is only opened when a reference is present.
pub(crate) fn resolve_config_keys(keys: &[String]) -> Vec<String> {
    if !keys.iter().any(|key| {
        key.trim()
            .starts_with(lumen_common::secrets::REFERENCE_PREFIX)
    }) {
        return keys.to_vec();
    }
    let store = lumen_common::secrets::global(&super::paths::lumen_data_dir());
    keys.iter()
        .filter_map(|key| lumen_common::secrets::resolve_reference(&store, key))
        .collect()
}

/// Merge key sources in precedence order: env, provider config, dotenv.
pub(crate) fn merge_key_sources(
    env_keys: &[String],
    config_keys: &[String],
    dotenv_keys: &[String],
) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for source in [env_keys, config_keys, dotenv_keys] {
        for key in source {
            push_unique(&mut out, key.trim());
        }
    }
    out
}

/// All configured OpenGateway API keys, deduplicated in source order.
///
/// Sources: env (`OPENGATEWAY_API_KEYS`, `OPENGATEWAY_API_KEY`), then
/// `LUMEN_PROVIDER_CONFIG` `opengateway.api_keys`, then
/// `~/.omp/agent/.env` (`OPENGATEWAY_API_KEYS`, `OPENGATEWAY_API_KEY`).
pub(crate) fn opengateway_keys() -> Vec<String> {
    let env_keys = env_key_sources();
    let config_keys = resolve_config_keys(&provider_config().opengateway.api_keys);
    let dotenv_keys = dotenv_key_sources();
    merge_key_sources(&env_keys, &config_keys, &dotenv_keys)
}

/// Build base URL order: env primary, config primary, fallback URLs, default.
pub(crate) fn merge_base_sources(
    env_base: Option<&str>,
    config_base: Option<&str>,
    fallback_urls: &str,
) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let push_base = |out: &mut Vec<String>, raw: &str| {
        let trimmed = raw.trim().trim_end_matches('/');
        push_unique(out, trimmed);
    };
    if let Some(raw) = env_base {
        push_base(&mut out, raw);
    }
    if let Some(raw) = config_base {
        push_base(&mut out, raw);
    }
    if out.is_empty() {
        push_base(&mut out, DEFAULT_OPENGATEWAY_BASE);
    }
    for raw in fallback_urls.split([',', ';', '\n', '\r']) {
        push_base(&mut out, raw);
    }
    out
}

/// Primary OpenGateway base URL followed by fallback URLs, deduplicated.
///
/// Order: `LUMEN_OPENGATEWAY_BASE_URL`, config `opengateway.base_url`,
/// `LUMEN_OPENGATEWAY_FALLBACK_URLS`, then the default base when no primary is set.
///
/// A plain `http://` URL for a non-loopback host is left out (the API key would cross the network in the
/// clear) unless `LUMEN_ALLOW_INSECURE_HTTP=1`; [`config_problems`] says which and why. The default
/// base is always kept, so a rejected override never leaves the provider without an endpoint.
pub(crate) fn opengateway_bases() -> Vec<String> {
    let env_base = env::var(BASE_URL_ENV)
        .ok()
        .filter(|value| !value.trim().is_empty());
    let config_base = provider_config().opengateway.base_url;
    let fallbacks = env::var(FALLBACK_URLS_ENV).unwrap_or_default();
    let bases = merge_base_sources(env_base.as_deref(), config_base.as_deref(), &fallbacks);
    keep_secure(bases, lumen_common::url_policy::insecure_allowed())
}

/// Drop bases that must not carry credentials (see [`opengateway_bases`]); never returns an empty list.
pub(crate) fn keep_secure(bases: Vec<String>, allow_insecure: bool) -> Vec<String> {
    let kept: Vec<String> = bases
        .into_iter()
        .filter(|base| {
            allow_insecure || lumen_common::url_policy::transport_problem(base, "").is_none()
        })
        .collect();
    if kept.is_empty() {
        vec![DEFAULT_OPENGATEWAY_BASE.trim_end_matches('/').to_string()]
    } else {
        kept
    }
}

/// Keys for a direct API provider, merged in precedence order: env, provider config section,
/// then `~/.omp/agent/.env`.
pub(crate) fn direct_api_keys(provider: &str) -> Vec<String> {
    let (many, single) = match provider {
        "anthropic" => (ANTHROPIC_KEYS_ENV, ANTHROPIC_KEY_ENV),
        "gemini" => (GEMINI_KEYS_ENV, GEMINI_KEY_ENV),
        _ => return Vec::new(),
    };
    let env_keys = env_key_sources_for(many, single);
    let config_section = provider_config();
    let config_keys = resolve_config_keys(&match provider {
        "anthropic" => config_section.anthropic.api_keys,
        "gemini" => config_section.gemini.api_keys,
        _ => Vec::new(),
    });
    let dotenv_keys = dotenv_key_sources_for(many, single);
    merge_key_sources(&env_keys, &config_keys, &dotenv_keys)
}

/// OpenAI transcription keys: `OPENAI_API_KEYS` / `OPENAI_API_KEY` from the environment and
/// `~/.omp/agent/.env`.
pub(crate) fn openai_keys() -> Vec<String> {
    let env_keys = env_key_sources_for("OPENAI_API_KEYS", "OPENAI_API_KEY");
    let dotenv_keys = dotenv_key_sources_for("OPENAI_API_KEYS", "OPENAI_API_KEY");
    merge_key_sources(&env_keys, &[], &dotenv_keys)
}

/// Base URL for a direct API provider: env override, config section, then the default. A plain
/// `http://` URL for a non-loopback host is ignored unless `LUMEN_ALLOW_INSECURE_HTTP=1`.
pub(crate) fn direct_api_base(provider: &str) -> String {
    let (base_env, default_base, config_base) = match provider {
        "anthropic" => (
            ANTHROPIC_BASE_ENV,
            DEFAULT_ANTHROPIC_BASE,
            provider_config().anthropic.base_url,
        ),
        "gemini" => (
            GEMINI_BASE_ENV,
            DEFAULT_GEMINI_BASE,
            provider_config().gemini.base_url,
        ),
        _ => return String::new(),
    };
    let env_base = env::var(base_env)
        .ok()
        .map(|value| value.trim().trim_end_matches('/').to_string())
        .filter(|value| !value.is_empty());
    let allow = lumen_common::url_policy::insecure_allowed();
    let acceptable =
        |base: &str| allow || lumen_common::url_policy::transport_problem(base, "").is_none();
    if let Some(base) = env_base.as_deref().filter(|base| acceptable(base)) {
        return base.to_string();
    }
    if let Some(base) = config_base.as_deref().filter(|base| acceptable(base)) {
        return base.to_string();
    }
    default_base.to_string()
}

/// Configured model ids and labels for a direct API provider, or the built-in list.
pub(crate) fn direct_api_models(provider: &str) -> Vec<(String, String)> {
    let configured = match provider {
        "anthropic" => provider_config().anthropic.models,
        "gemini" => provider_config().gemini.models,
        _ => None,
    };
    if let Some(models) = configured {
        return models;
    }
    match provider {
        "anthropic" => vec![
            (
                "claude-sonnet-4-5".to_string(),
                "Claude Sonnet 4.5".to_string(),
            ),
            (
                "claude-haiku-4-5".to_string(),
                "Claude Haiku 4.5".to_string(),
            ),
            ("claude-opus-4-1".to_string(), "Claude Opus 4.1".to_string()),
        ],
        "gemini" => vec![
            ("gemini-2.5-pro".to_string(), "Gemini 2.5 Pro".to_string()),
            (
                "gemini-2.5-flash".to_string(),
                "Gemini 2.5 Flash".to_string(),
            ),
        ],
        _ => Vec::new(),
    }
}

/// Problems with the provider configuration, as text a user can act on (empty when it is fine).
pub fn config_problems() -> Vec<String> {
    let env_base = env::var(BASE_URL_ENV)
        .ok()
        .filter(|value| !value.trim().is_empty());
    let config_base = provider_config().opengateway.base_url;
    let fallbacks = env::var(FALLBACK_URLS_ENV).unwrap_or_default();
    let allow = lumen_common::url_policy::insecure_allowed();
    let mut problems = Vec::new();
    for base in merge_base_sources(env_base.as_deref(), config_base.as_deref(), &fallbacks) {
        if allow && base.starts_with("http://") {
            continue;
        }
        if let Some(problem) =
            lumen_common::url_policy::transport_problem(&base, "OpenGateway base URL")
        {
            problems.push(format!("{problem}; it is not used"));
        }
    }
    let section = provider_config();
    for (label, env_name, config_base) in [
        (
            "Anthropic base URL",
            ANTHROPIC_BASE_ENV,
            section.anthropic.base_url,
        ),
        ("Gemini base URL", GEMINI_BASE_ENV, section.gemini.base_url),
    ] {
        let env_base = env::var(env_name)
            .ok()
            .filter(|value| !value.trim().is_empty());
        for base in [env_base, config_base].into_iter().flatten() {
            if allow && base.trim_start().starts_with("http://") {
                continue;
            }
            if let Some(problem) = lumen_common::url_policy::transport_problem(&base, label) {
                problems.push(format!("{problem}; it is not used"));
            }
        }
    }
    problems
}
