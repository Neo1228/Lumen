use crate::config::models_yml::clean_scalar;
use crate::config::paths::omp_agent_dir;
use crate::config::provider_config::provider_config;
use lumen_common::secrets::Secret;
use std::collections::HashMap;
use std::fs;

pub(crate) const DEFAULT_OPENGATEWAY_BASE: &str = "https://apis.opengateway.ai/v1";
/// Default Anthropic Messages API base.
pub(crate) const DEFAULT_ANTHROPIC_BASE: &str = "https://api.anthropic.com";
/// Default Gemini generateContent API base.
pub(crate) const DEFAULT_GEMINI_BASE: &str = "https://generativelanguage.googleapis.com";
/// Default OpenAI-compatible API base.
pub(crate) const DEFAULT_OPENAI_BASE: &str = "https://api.openai.com/v1";
/// Where Ollama listens when nothing says otherwise.
pub(crate) const DEFAULT_OLLAMA_BASE: &str = "http://127.0.0.1:11434";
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
pub(crate) fn parse_key_list(raw: &str) -> Vec<Secret> {
    let mut out: Vec<Secret> = Vec::new();
    for part in raw.split([',', ';', '\n', '\r']) {
        push_unique(&mut out, part.trim());
    }
    out
}

pub(super) fn push_unique<T>(out: &mut Vec<T>, value: &str)
where
    T: From<String> + PartialEq<T>,
{
    if value.is_empty() {
        return;
    }
    let value = T::from(value.to_string());
    if !out.contains(&value) {
        out.push(value);
    }
}

fn env_key_sources_for(many: &str, single: &str) -> Vec<Secret> {
    let mut out: Vec<Secret> = Vec::new();
    if let Ok(raw) = lumen_common::proc::login_env::var(many) {
        for key in parse_key_list(&raw) {
            push_unique(&mut out, key.expose());
        }
    }
    if let Ok(raw) = lumen_common::proc::login_env::var(single) {
        push_unique(&mut out, raw.trim());
    }
    out
}

fn dotenv_key_sources_for(many: &str, single: &str) -> Vec<Secret> {
    let mut out: Vec<Secret> = Vec::new();
    if let Some(dir) = omp_agent_dir()
        && let Ok(content) = fs::read_to_string(dir.join(".env"))
    {
        let map = parse_dotenv(&content);
        if let Some(raw) = map.get(many) {
            for key in parse_key_list(raw) {
                push_unique(&mut out, key.expose());
            }
        }
        if let Some(raw) = map.get(single) {
            push_unique(&mut out, raw.trim());
        }
    }
    out
}

fn env_key_sources() -> Vec<Secret> {
    env_key_sources_for(API_KEYS_ENV, API_KEY_ENV)
}

fn dotenv_key_sources() -> Vec<Secret> {
    dotenv_key_sources_for(API_KEYS_ENV, API_KEY_ENV)
}

/// Replace `secret:<account>` references in config keys by the stored values; references that do not
/// resolve are dropped. The secret store is only opened when a reference is present.
pub(crate) fn resolve_config_keys(keys: &[Secret]) -> Vec<Secret> {
    if !keys.iter().any(|key| {
        key.expose()
            .trim()
            .starts_with(lumen_common::secrets::REFERENCE_PREFIX)
    }) {
        return keys.to_vec();
    }
    let store = lumen_common::secrets::global(&super::paths::lumen_data_dir());
    keys.iter()
        .filter_map(|key| lumen_common::secrets::resolve_reference(&store, key.expose()))
        .map(Secret::from)
        .collect()
}

/// Merge key sources in precedence order: env, provider config, dotenv.
pub(crate) fn merge_key_sources(
    env_keys: &[Secret],
    config_keys: &[Secret],
    dotenv_keys: &[Secret],
) -> Vec<Secret> {
    let mut out: Vec<Secret> = Vec::new();
    for source in [env_keys, config_keys, dotenv_keys] {
        for key in source {
            push_unique(&mut out, key.expose().trim());
        }
    }
    out
}

/// All configured OpenGateway API keys, deduplicated in source order.
///
/// Sources: env (`OPENGATEWAY_API_KEYS`, `OPENGATEWAY_API_KEY`), then
/// `LUMEN_PROVIDER_CONFIG` `opengateway.api_keys`, then
/// `~/.omp/agent/.env` (`OPENGATEWAY_API_KEYS`, `OPENGATEWAY_API_KEY`).
pub(crate) fn opengateway_keys() -> Vec<Secret> {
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
/// clear) unless `LUMEN_ALLOW_INSECURE_HTTP=1`. The default
/// base is always kept, so a rejected override never leaves the provider without an endpoint.
pub(crate) fn opengateway_bases() -> Vec<String> {
    let env_base = lumen_common::proc::login_env::var(BASE_URL_ENV)
        .ok()
        .filter(|value| !value.trim().is_empty());
    let config_base = provider_config().opengateway.base_url;
    let fallbacks = lumen_common::proc::login_env::var(FALLBACK_URLS_ENV).unwrap_or_default();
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

/// The OpenAI-compatible base URL, and whether one was configured: `LUMEN_OPENAI_BASE_URL`,
/// config `openai.base_url`, `OPENAI_BASE_URL`, then OpenAI itself. A plain `http://` URL for a
/// non-loopback host is ignored unless `LUMEN_ALLOW_INSECURE_HTTP=1`.
pub(crate) fn openai_base() -> (String, bool) {
    let var = |name: &str| {
        lumen_common::proc::login_env::var(name)
            .ok()
            .map(|value| value.trim().trim_end_matches('/').to_string())
            .filter(|value| !value.is_empty())
    };
    let allow = lumen_common::url_policy::insecure_allowed();
    [
        var("LUMEN_OPENAI_BASE_URL"),
        provider_config().openai.base_url,
        var("OPENAI_BASE_URL"),
    ]
    .into_iter()
    .flatten()
    .find(|base| allow || lumen_common::url_policy::transport_problem(base, "").is_none())
    .map_or_else(
        || (DEFAULT_OPENAI_BASE.to_string(), false),
        |base| {
            let custom = base != DEFAULT_OPENAI_BASE;
            (base, custom)
        },
    )
}

/// Keys for OpenAI-compatible chat. A key belongs to the endpoint it was made for: with a custom
/// base URL in the config file only the file's keys go there, never `OPENAI_API_KEY`.
pub(crate) fn openai_chat_keys(custom_base: bool) -> Vec<Secret> {
    let section = provider_config().openai;
    let config_keys = resolve_config_keys(&section.api_keys);
    if custom_base && section.base_url.is_some() {
        return config_keys;
    }
    let env_keys = env_key_sources_for("OPENAI_API_KEYS", "OPENAI_API_KEY");
    let dotenv_keys = dotenv_key_sources_for("OPENAI_API_KEYS", "OPENAI_API_KEY");
    merge_key_sources(&env_keys, &config_keys, &dotenv_keys)
}

/// The Ollama server: `OLLAMA_HOST`, config `ollama.base_url`, then this computer.
pub(crate) fn ollama_base() -> String {
    lumen_common::proc::login_env::var("OLLAMA_HOST")
        .ok()
        .and_then(|value| normalize_ollama_host(&value))
        .or_else(|| {
            provider_config()
                .ollama
                .base_url
                .and_then(|value| normalize_ollama_host(&value))
        })
        .unwrap_or_else(|| DEFAULT_OLLAMA_BASE.to_string())
}

/// `OLLAMA_HOST` as Ollama reads it (`host`, `host:port`, `0.0.0.0` or a URL) as a base URL.
/// Ollama takes no credential, so a server on the network may be plain `http://`.
pub(crate) fn normalize_ollama_host(raw: &str) -> Option<String> {
    let raw = raw.trim().trim_end_matches('/');
    if raw.is_empty() {
        return None;
    }
    let (scheme, rest, explicit_scheme) = match raw.split_once("://") {
        Some((scheme, rest)) if matches!(scheme, "http" | "https") => (scheme, rest, true),
        Some(_) => return None,
        None => ("http", raw, false),
    };
    let (authority, path) = match rest.find('/') {
        Some(at) => rest.split_at(at),
        None => (rest, ""),
    };
    if authority.contains('@') || authority.contains(char::is_whitespace) {
        return None;
    }
    let (mut host, mut port) = match authority.rsplit_once(':') {
        Some((host, port)) if !port.contains(']') && port.parse::<u16>().is_ok() => {
            (host.to_string(), Some(port.to_string()))
        }
        _ => (authority.to_string(), None),
    };
    // `0.0.0.0` is where a server listens, not an address to call.
    if host.is_empty() || host == "0.0.0.0" || host == "[::]" {
        host = "127.0.0.1".to_string();
    }
    if port.is_none() && !explicit_scheme {
        port = Some("11434".to_string());
    }
    let port = port.map(|port| format!(":{port}")).unwrap_or_default();
    Some(format!("{scheme}://{host}{port}{path}"))
}

/// Keys for a direct API provider, merged in precedence order: env, provider config section,
/// then `~/.omp/agent/.env`.
pub(crate) fn direct_api_keys(provider: &str) -> Vec<Secret> {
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
pub(crate) fn openai_keys() -> Vec<Secret> {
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
    let env_base = lumen_common::proc::login_env::var(base_env)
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

/// The `openai.models` list of the provider config, when it has one.
pub(crate) fn openai_models() -> Option<Vec<(String, String)>> {
    provider_config().openai.models
}

/// Configured model ids and labels for a direct API provider, or the built-in list.
pub(crate) fn direct_api_models(provider: &str) -> Vec<(String, String)> {
    let configured = match provider {
        "anthropic" => provider_config().anthropic.models,
        "gemini" => provider_config().gemini.models,
        _ => None,
    };
    configured.unwrap_or_else(|| default_direct_models(provider))
}

/// The models offered for a direct provider nobody configured: the first is the first-run pick.
pub(crate) fn default_direct_models(provider: &str) -> Vec<(String, String)> {
    match provider {
        "anthropic" => vec![
            // Current ids, read 2026-12-28 from
            // <https://platform.claude.com/docs/en/models/overview>. Sonnet 4.5 and Opus 4.1 are
            // retired on Anthropic's own API.
            (
                "claude-sonnet-5-6".to_string(),
                "Claude Sonnet 5.6".to_string(),
            ),
            ("claude-opus-5-6".to_string(), "Claude Opus 5.6".to_string()),
            (
                "claude-haiku-5-5".to_string(),
                "Claude Haiku 5.5".to_string(),
            ),
        ],
        // The documented replacements of the 2.5 names, which the API has routed to them since
        // 2026-12-01 (<https://ai.google.dev/gemini-api/docs/deprecations>).
        "gemini" => vec![
            (
                "gemini-3.8-flash".to_string(),
                "Gemini 3.8 Flash".to_string(),
            ),
            (
                "gemini-3.5-flash-lite".to_string(),
                "Gemini 3.5 Flash-Lite".to_string(),
            ),
        ],
        _ => Vec::new(),
    }
}
