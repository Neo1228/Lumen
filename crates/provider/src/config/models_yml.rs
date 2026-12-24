use crate::config::paths::{home_dir, omp_agent_dir};
use crate::config::provider_config::provider_config;
use std::env;
use std::fs;
use std::path::PathBuf;

pub(crate) const DEFAULT_OPENGATEWAY_MODELS: [(&str, &str); 2] = [
    (
        "deepseek/deepseek-v4.1-flash-eco",
        "DeepSeek V4.1 Flash Eco",
    ),
    ("amazon/ergo-1.0-ultrafast", "Amazon Ergo 1.0 Ultrafast"),
];

pub(super) fn clean_scalar(raw: &str) -> String {
    let mut s = raw.trim();
    // Strip a trailing YAML comment preceded by whitespace.
    if let Some(idx) = s.find(" #") {
        s = &s[..idx];
    }
    let s = s.trim();
    let bytes = s.as_bytes();
    if bytes.len() >= 2 {
        let first = bytes[0];
        let last = bytes[bytes.len() - 1];
        if (first == b'"' && last == b'"') || (first == b'\'' && last == b'\'') {
            return s[1..s.len() - 1].to_string();
        }
    }
    s.to_string()
}

/// Parse model entries for the `opengateway` provider from a `models.yml` file.
/// Returns `(id, label)` pairs. Label falls back to the id when `name` is absent.
pub(crate) fn parse_models_yml(content: &str) -> Vec<(String, String)> {
    let mut models: Vec<(String, String)> = Vec::new();
    let mut in_provider = false;
    let mut provider_indent = 0usize;
    let mut current: Option<(String, Option<String>)> = None;

    let flush = |current: &mut Option<(String, Option<String>)>,
                 out: &mut Vec<(String, String)>| {
        if let Some((id, name)) = current.take()
            && !id.is_empty()
        {
            let label = name.filter(|n| !n.is_empty()).unwrap_or_else(|| id.clone());
            out.push((id, label));
        }
    };

    for raw in content.lines() {
        let line = raw.trim_end();
        let trimmed = line.trim_start();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = line.len().saturating_sub(trimmed.len());

        if !in_provider {
            if trimmed == "opengateway:" {
                in_provider = true;
                provider_indent = indent;
            }
            continue;
        }

        if indent <= provider_indent && !trimmed.starts_with('-') {
            flush(&mut current, &mut models);
            break;
        }

        if let Some(rest) = trimmed.strip_prefix("- id:") {
            flush(&mut current, &mut models);
            current = Some((clean_scalar(rest), None));
        } else if let Some(rest) = trimmed.strip_prefix("- name:")
            && let Some((_, name)) = current.as_mut()
            && name.is_none()
        {
            *name = Some(clean_scalar(rest));
        } else if let Some(rest) = trimmed.strip_prefix("id:") {
            if current.is_none() {
                current = Some((clean_scalar(rest), None));
            }
        } else if let Some(rest) = trimmed.strip_prefix("name:")
            && let Some((_, name)) = current.as_mut()
            && name.is_none()
        {
            *name = Some(clean_scalar(rest));
        }
    }
    flush(&mut current, &mut models);
    models
}

/// Deduplicate parsed models; the built-in list stands in for an empty one.
pub(crate) fn merge_with_fallback(parsed: Vec<(String, String)>) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for (id, label) in parsed {
        if !id.is_empty() && !out.iter().any(|(existing, _)| existing == &id) {
            out.push((id, label));
        }
    }
    // The built-in entries only stand in when nothing is defined.
    if out.is_empty() {
        out = DEFAULT_OPENGATEWAY_MODELS
            .iter()
            .map(|(id, label)| (id.to_string(), label.to_string()))
            .collect();
    }
    out
}

pub(super) fn model_file_candidates_from(
    explicit: Option<PathBuf>,
    xdg_config_home: Option<PathBuf>,
    home: Option<PathBuf>,
    omp_agent: Option<PathBuf>,
) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    if let Some(path) = explicit {
        out.push(path);
    }
    if let Some(xdg) = xdg_config_home {
        out.push(xdg.join("lumen").join("models.yml"));
    }
    if let Some(home) = home {
        out.push(home.join(".config").join("lumen").join("models.yml"));
    }
    if let Some(dir) = omp_agent {
        out.push(dir.join("models.yml"));
    }
    out
}

/// Candidate `models.yml` paths in precedence order.
///
/// Order: `LUMEN_MODELS_FILE`, `$XDG_CONFIG_HOME/lumen/models.yml`,
/// `~/.config/lumen/models.yml`, `~/.omp/agent/models.yml`.
pub(crate) fn models_file_candidates() -> Vec<PathBuf> {
    model_file_candidates_from(
        env::var_os("LUMEN_MODELS_FILE")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from),
        env::var_os("XDG_CONFIG_HOME")
            .filter(|value| !value.is_empty())
            .map(PathBuf::from),
        home_dir(),
        omp_agent_dir(),
    )
}

/// Read the first readable model file from an ordered candidate list.
pub(crate) fn read_first_models_file(candidates: &[PathBuf]) -> Option<String> {
    for path in candidates {
        if let Ok(content) = fs::read_to_string(path) {
            return Some(content);
        }
    }
    None
}

/// Model entries with fallback defaults guaranteed to be present.
///
/// Config `models` take precedence over discovered `models.yml` files.
pub(crate) fn opengateway_models() -> Vec<(String, String)> {
    let config = provider_config();
    if let Some(models) = config.opengateway.models {
        return merge_with_fallback(models);
    }
    let parsed = read_first_models_file(&models_file_candidates())
        .map(|content| parse_models_yml(&content))
        .unwrap_or_default();
    merge_with_fallback(parsed)
}

#[cfg(test)]
mod fallback_tests {
    use super::*;

    #[test]
    fn configured_models_replace_the_built_in_list() {
        let own = vec![("a".to_string(), "Model A".to_string())];
        assert_eq!(merge_with_fallback(own.clone()), own);
        assert_eq!(
            merge_with_fallback(Vec::new()).len(),
            DEFAULT_OPENGATEWAY_MODELS.len()
        );
    }
}
