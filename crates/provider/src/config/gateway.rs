use crate::config::models_yml::clean_scalar;
use crate::config::paths::omp_agent_dir;
use crate::config::provider_config::provider_config;
use std::collections::HashMap;
use std::env;
use std::fs;

pub(crate) const DEFAULT_OPENGATEWAY_BASE: &str = "https://apis.opengateway.ai/v1";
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

fn env_key_sources() -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if let Ok(raw) = env::var(API_KEYS_ENV) {
        for key in parse_key_list(&raw) {
            push_unique(&mut out, &key);
        }
    }
    if let Ok(raw) = env::var(API_KEY_ENV) {
        push_unique(&mut out, raw.trim());
    }
    out
}

fn dotenv_key_sources() -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if let Some(dir) = omp_agent_dir()
        && let Ok(content) = fs::read_to_string(dir.join(".env"))
    {
        let map = parse_dotenv(&content);
        if let Some(raw) = map.get(API_KEYS_ENV) {
            for key in parse_key_list(raw) {
                push_unique(&mut out, &key);
            }
        }
        if let Some(raw) = map.get(API_KEY_ENV) {
            push_unique(&mut out, raw.trim());
        }
    }
    out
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
    let config_keys = provider_config().opengateway.api_keys;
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
    problems
}
