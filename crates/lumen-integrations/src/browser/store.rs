//! JSON stores keyed by workspace (`{ "<workspace key>": [item, ...] }`) used
//! by the browser history and the design annotations.

use crate::error::IntegrationsError;
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read};
use std::path::Path;

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::error::ResultExt;

const MAX_STORE_BYTES: u64 = 4 * 1024 * 1024;

type Map<T> = BTreeMap<String, Vec<T>>;

fn load_map<T: DeserializeOwned>(path: &Path) -> Result<Map<T>, IntegrationsError> {
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Map::new()),
        Err(err) => return Err(format!("failed to read {}: {err}", path.display()).into()),
    };
    let mut text = String::new();
    file.take(MAX_STORE_BYTES.saturating_add(1))
        .read_to_string(&mut text)
        .ctx(format_args!("failed to read {}", path.display()))?;
    if text.len() as u64 > MAX_STORE_BYTES {
        return Err(format!("{} exceeds {MAX_STORE_BYTES} bytes", path.display()).into());
    }
    if text.trim().is_empty() {
        return Ok(Map::new());
    }
    serde_json::from_str(&text).ctx(format_args!("failed to parse {}", path.display()))
}

fn save_map<T: Serialize>(path: &Path, map: &Map<T>) -> Result<(), IntegrationsError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).ctx(format_args!("failed to create {}", parent.display()))?;
    }
    let text = serde_json::to_string_pretty(map)
        .ctx(format_args!("failed to encode {}", path.display()))?;
    lumen_core::fsutil::write_private(path, text)
        .ctx(format_args!("failed to save {}", path.display()))
}

/// The items stored under `key` (empty when the workspace has none).
pub(super) fn load_list<T: DeserializeOwned>(
    path: &Path,
    key: &str,
) -> Result<Vec<T>, IntegrationsError> {
    Ok(load_map(path)?.remove(key).unwrap_or_default())
}

/// Run `edit` on the list stored under `key` and persist the store when it
/// reports a change. A list left empty is dropped from the store.
pub(super) fn update_list<T, R>(
    path: &Path,
    key: &str,
    edit: impl FnOnce(&mut Vec<T>) -> (R, bool),
) -> Result<R, IntegrationsError>
where
    T: Serialize + DeserializeOwned,
{
    let mut map: Map<T> = load_map(path)?;
    let list = map.entry(key.to_owned()).or_default();
    let (result, changed) = edit(list);
    if list.is_empty() {
        map.remove(key);
    }
    if changed {
        save_map(path, &map)?;
    }
    Ok(result)
}
