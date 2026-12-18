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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser::tests::temp_dir;

    #[test]
    fn update_list_persists_only_changes_and_drops_empty_lists() -> Result<(), String> {
        let tmp = temp_dir("store")?;
        let path = tmp.join("nested").join("store.json");
        assert!(load_list::<u32>(&path, "w")?.is_empty());

        // An unchanged edit never creates the file.
        update_list::<u32, _>(&path, "w", |_| ((), false))?;
        assert!(!path.exists());

        update_list(&path, "w", |list: &mut Vec<u32>| {
            list.push(7);
            ((), true)
        })?;
        assert_eq!(load_list::<u32>(&path, "w")?, vec![7]);
        assert!(load_list::<u32>(&path, "other")?.is_empty());

        let removed = update_list(&path, "w", |list: &mut Vec<u32>| {
            list.clear();
            (true, true)
        })?;
        assert!(removed);
        let raw = fs::read_to_string(&path).map_err(|err| err.to_string())?;
        assert_eq!(raw.trim(), "{}");
        let _ = fs::remove_dir_all(&tmp);
        Ok(())
    }

    #[test]
    fn load_rejects_corrupt_and_oversized_files_but_accepts_blank() -> Result<(), String> {
        let tmp = temp_dir("store-bad")?;
        let path = tmp.join("store.json");
        fs::write(&path, "  \n").map_err(|err| err.to_string())?;
        assert!(load_list::<u32>(&path, "w")?.is_empty());
        fs::write(&path, "{not json").map_err(|err| err.to_string())?;
        let err = load_list::<u32>(&path, "w")
            .err()
            .map(|err| err.to_string())
            .unwrap_or_default();
        assert!(err.starts_with("failed to parse "), "{err}");
        let huge = " ".repeat(MAX_STORE_BYTES as usize + 1);
        fs::write(&path, huge).map_err(|err| err.to_string())?;
        let err = load_list::<u32>(&path, "w")
            .err()
            .map(|err| err.to_string())
            .unwrap_or_default();
        assert!(err.contains("exceeds"), "{err}");
        let _ = fs::remove_dir_all(&tmp);
        Ok(())
    }
}
