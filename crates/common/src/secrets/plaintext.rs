//! Moving plaintext API keys out of the provider config file into the secret store.
//!
//! Scanning never changes anything. [`apply_migration`] is called only after the user consented in the
//! Privacy pane: it stores every key first, reads each one back, and only then rewrites the config file
//! with `secret:<account>` references (the readers resolve those through [`super::resolve_reference`]).

use std::path::Path;

use serde_json::Value;

use super::{REFERENCE_PREFIX, SecretError, SecretStore};

/// One plaintext key found in a config file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MigrationCandidate {
    /// JSON path of the array holding the key, e.g. `["opengateway", "api_keys"]`.
    pub path: Vec<String>,
    /// Index inside that array.
    pub index: usize,
    /// Account the key will be stored under.
    pub account: String,
    /// Length of the key in characters; the key itself is never shown.
    pub length: usize,
}

/// Outcome of [`apply_migration`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MigrationReport {
    /// Keys moved into the store and replaced by references.
    pub moved: usize,
    /// Keys left in place because the file changed since the scan.
    pub skipped: usize,
}

fn sanitize(segment: &str) -> String {
    segment
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn account_for(path: &[String], index: usize) -> String {
    let joined: Vec<String> = path.iter().map(|segment| sanitize(segment)).collect();
    format!("provider:{}.{index}", joined.join("."))
}

fn key_arrays(root: &Value) -> Vec<Vec<String>> {
    let mut paths = Vec::new();
    if let Some(object) = root.as_object() {
        for section in ["opengateway", "anthropic", "gemini"] {
            if object
                .get(section)
                .and_then(|value| value.get("api_keys"))
                .is_some_and(Value::is_array)
            {
                paths.push(vec![section.to_owned(), "api_keys".to_owned()]);
            }
        }
        if let Some(profiles) = object.get("profiles").and_then(Value::as_object) {
            for (id, profile) in profiles {
                if profile.get("api_keys").is_some_and(Value::is_array) {
                    paths.push(vec![
                        "profiles".to_owned(),
                        id.clone(),
                        "api_keys".to_owned(),
                    ]);
                }
            }
        }
    }
    paths
}

fn array_at<'a>(root: &'a mut Value, path: &[String]) -> Option<&'a mut Vec<Value>> {
    let mut node = root;
    for segment in path {
        node = node.get_mut(segment.as_str())?;
    }
    node.as_array_mut()
}

/// Plaintext keys in the provider config at `path` (empty when the file is missing or has none).
#[must_use]
pub fn scan_provider_config(path: &Path) -> Vec<MigrationCandidate> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let Ok(root) = serde_json::from_str::<Value>(&text) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for array_path in key_arrays(&root) {
        let mut node = &root;
        for segment in &array_path {
            node = &node[segment.as_str()];
        }
        for (index, key) in node.as_array().into_iter().flatten().enumerate() {
            let Some(key) = key.as_str().map(str::trim) else {
                continue;
            };
            if key.is_empty() || key.starts_with(REFERENCE_PREFIX) {
                continue;
            }
            found.push(MigrationCandidate {
                account: account_for(&array_path, index),
                path: array_path.clone(),
                index,
                length: key.chars().count(),
            });
        }
    }
    found
}

/// Move the `candidates` of the config at `path` into `store` and rewrite the file with references.
///
/// # Errors
/// A key could not be stored or read back, or the file could not be rewritten. Nothing is rewritten
/// unless every key was stored and verified first.
pub fn apply_migration(
    store: &SecretStore,
    path: &Path,
    candidates: &[MigrationCandidate],
) -> Result<MigrationReport, SecretError> {
    let text = std::fs::read_to_string(path).map_err(|err| SecretError::Io(err.to_string()))?;
    let mut root: Value =
        serde_json::from_str(&text).map_err(|err| SecretError::Unreadable(err.to_string()))?;
    let mut report = MigrationReport::default();
    let mut replacements: Vec<(&MigrationCandidate, String)> = Vec::new();
    for candidate in candidates {
        let value = array_at(&mut root, &candidate.path)
            .and_then(|array| array.get(candidate.index))
            .and_then(Value::as_str)
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty() && !value.starts_with(REFERENCE_PREFIX));
        let Some(value) = value else {
            report.skipped += 1;
            continue;
        };
        store.put(&candidate.account, &value)?;
        if store.get(&candidate.account)?.as_deref() != Some(value.as_str()) {
            return Err(SecretError::Tool(
                "a stored key did not read back; the config file was left unchanged".into(),
            ));
        }
        replacements.push((
            candidate,
            format!("{REFERENCE_PREFIX}{}", candidate.account),
        ));
    }
    for (candidate, reference) in replacements {
        if let Some(slot) =
            array_at(&mut root, &candidate.path).and_then(|array| array.get_mut(candidate.index))
        {
            *slot = Value::String(reference);
            report.moved += 1;
        }
    }
    if report.moved > 0 {
        let out =
            serde_json::to_string_pretty(&root).map_err(|err| SecretError::Io(err.to_string()))?;
        super::file::write_private(path, out.as_bytes())
            .map_err(|err| SecretError::Io(err.to_string()))?;
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup(name: &str, json: &str) -> (std::path::PathBuf, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("lumen-mig-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let cfg = dir.join("provider.json");
        std::fs::write(&cfg, json).unwrap();
        (dir, cfg)
    }

    const CONFIG: &str = r#"{
      "opengateway": {"base_url": "https://gw.test", "api_keys": ["sk-one", "secret:already", "sk-two"]},
      "profiles": {"work team": {"api_keys": ["sk-work"]}}
    }"#;

    #[test]
    fn scan_lists_plaintext_keys_without_values_and_skips_references() {
        let (dir, cfg) = setup("scan", CONFIG);
        let found = scan_provider_config(&cfg);
        let accounts: Vec<&str> = found.iter().map(|c| c.account.as_str()).collect();
        assert_eq!(
            accounts,
            [
                "provider:opengateway.api_keys.0",
                "provider:opengateway.api_keys.2",
                "provider:profiles.work_team.api_keys.0"
            ]
        );
        assert_eq!(found[0].length, 6);
        assert_eq!(
            std::fs::read_to_string(&cfg).unwrap(),
            CONFIG,
            "scan must not write"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn apply_moves_keys_and_leaves_references_that_resolve() {
        let (dir, cfg) = setup("apply", CONFIG);
        let store = SecretStore::file_only(&dir);
        let found = scan_provider_config(&cfg);
        let report = apply_migration(&store, &cfg, &found).unwrap();
        assert_eq!(
            report,
            MigrationReport {
                moved: 3,
                skipped: 0
            }
        );
        let text = std::fs::read_to_string(&cfg).unwrap();
        assert!(
            !text.contains("sk-one") && !text.contains("sk-work"),
            "{text}"
        );
        assert!(text.contains("secret:provider:opengateway.api_keys.0"));
        assert_eq!(
            store
                .get("provider:opengateway.api_keys.2")
                .unwrap()
                .as_deref(),
            Some("sk-two")
        );
        assert!(
            scan_provider_config(&cfg).is_empty(),
            "second scan finds nothing"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_store_leaves_the_config_untouched() {
        let (dir, cfg) = setup("fail", CONFIG);
        let store = SecretStore::file_only(&dir);
        // Make the file backend unwritable by occupying its path with a directory.
        std::fs::create_dir_all(dir.join("secrets.json")).unwrap();
        let found = scan_provider_config(&cfg);
        assert!(apply_migration(&store, &cfg, &found).is_err());
        assert_eq!(std::fs::read_to_string(&cfg).unwrap(), CONFIG);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
