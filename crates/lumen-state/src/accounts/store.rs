//! Reading and mirroring the provider profile file.

use super::*;

pub(super) fn provider_config_path(data_dir: &Path) -> PathBuf {
    lumen_common::proc::login_env::var_os("LUMEN_PROVIDER_CONFIG")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| data_dir.join(PROVIDER_FILE))
}

pub(super) fn parse_profiles(root: &Map<String, Value>) -> Vec<AccountProfile> {
    let mut profiles: Vec<AccountProfile> = Vec::new();
    if let Some(map) = root.get("profiles").and_then(Value::as_object) {
        for (id, value) in map {
            let Ok(mut profile) = serde_json::from_value::<AccountProfile>(value.clone()) else {
                continue;
            };
            if profile.id.is_empty() {
                profile.id.clone_from(id);
            }
            if profile.name.is_empty() {
                profile.name.clone_from(id);
            }
            profiles.push(profile);
        }
    }
    if profiles.is_empty()
        && let Some(gateway) = root.get("opengateway").and_then(Value::as_object)
    {
        let mut profile = AccountProfile {
            id: "default".to_owned(),
            name: "Default".to_owned(),
            provider: "opengateway".to_owned(),
            base_url: gateway
                .get("base_url")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            ..AccountProfile::default()
        };
        if let Some(keys) = gateway.get("api_keys").and_then(Value::as_array) {
            for key in keys {
                if let Some(key) = key.as_str().map(str::trim).filter(|key| !key.is_empty())
                    && !profile.api_keys.iter().any(|existing| existing == key)
                {
                    profile.api_keys.push(key.to_owned());
                }
            }
        }
        if let Some(models) = gateway.get("models").and_then(Value::as_array) {
            for entry in models {
                let Some(id) = entry.get("id").and_then(Value::as_str) else {
                    continue;
                };
                let name = entry
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or(id)
                    .to_owned();
                profile.models.push(AccountModel {
                    id: id.to_owned(),
                    name,
                });
            }
        }
        if !profile.base_url.is_empty()
            || !profile.api_keys.is_empty()
            || !profile.models.is_empty()
        {
            profiles.push(profile);
        }
    }
    profiles.truncate(MAX_PROFILES);
    profiles
}

pub(super) fn load_file(path: &Path) -> (Vec<AccountProfile>, String, Map<String, Value>) {
    let empty = Map::new();
    let text = match crate::persist::read_capped_at(path, MAX_BYTES) {
        Ok(text) => text,
        Err(_) => return (parse_profiles(&empty), String::new(), empty),
    };
    let Ok(Value::Object(root)) = serde_json::from_str::<Value>(&text) else {
        return (parse_profiles(&empty), String::new(), empty);
    };
    let profiles = parse_profiles(&root);
    let mut active = root
        .get("active")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    if !profiles.iter().any(|profile| profile.id == active) {
        active = profiles
            .first()
            .map(|profile| profile.id.clone())
            .unwrap_or_default();
    }
    (profiles, active, root)
}

/// Mirror the active profile into the file's `opengateway` block so the provider reads it.
pub(super) fn apply_mirror(root: &mut Map<String, Value>, profile: &AccountProfile) {
    let Some(provider) = profile_provider_for(profile.provider_id()) else {
        return;
    };
    let mut gateway = root
        .get(provider)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    if profile.base_url.trim().is_empty() {
        gateway.remove("base_url");
    } else {
        gateway.insert("base_url".to_owned(), json!(profile.base_url.trim()));
    }
    gateway.insert("api_keys".to_owned(), json!(profile.api_keys));
    if profile.models.is_empty() {
        gateway.remove("models");
    } else {
        let models: Vec<Value> = profile
            .models
            .iter()
            .filter(|model| !model.id.trim().is_empty())
            .map(|model| {
                let name = if model.name.trim().is_empty() {
                    model.id.trim()
                } else {
                    model.name.trim()
                };
                json!({ "id": model.id.trim(), "name": name })
            })
            .collect();
        gateway.insert("models".to_owned(), Value::Array(models));
    }
    root.insert(provider.to_owned(), Value::Object(gateway));
}

pub(super) fn profile_id_from(name: &str, taken: &[AccountProfile]) -> String {
    let slug: String = name
        .trim()
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() {
                ch.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let base = slug.trim_matches('-').to_owned();
    let base = if base.is_empty() {
        "profile".to_owned()
    } else {
        base.chars().take(32).collect()
    };
    if !taken.iter().any(|profile| profile.id == base) {
        return base;
    }
    for index in 2..=99 {
        let candidate = format!("{base}-{index}");
        if !taken.iter().any(|profile| profile.id == candidate) {
            return candidate;
        }
    }
    format!("{base}-{}", taken.len().saturating_add(1))
}

pub(super) fn parse_keys(raw: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for part in raw.split([',', ';', '\n', '\r']) {
        let key = part.trim();
        if !key.is_empty() && !out.iter().any(|existing| existing == key) {
            out.push(key.to_owned());
        }
    }
    out
}

pub(super) fn parse_models(raw: &str) -> Vec<AccountModel> {
    let mut out: Vec<AccountModel> = Vec::new();
    for part in raw.split([',', ';', '\n', '\r']) {
        let entry = part.trim();
        if entry.is_empty() {
            continue;
        }
        let (id, name) = entry
            .split_once('=')
            .map_or((entry, entry), |(id, name)| (id.trim(), name.trim()));
        if !id.is_empty() && !out.iter().any(|model| model.id == id) {
            out.push(AccountModel {
                id: id.to_owned(),
                name: if name.is_empty() { id } else { name }.to_owned(),
            });
        }
    }
    out
}
