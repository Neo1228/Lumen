//! `<data>/plugins.lock.json`: where each installed plugin came from and which exact content was
//! installed. It lives outside the plugin folder, so it never changes the content hash.

use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::io::Read as _;
use std::path::Path;
use std::time::Duration;

const FILE: &str = "plugins.lock.json";
const LOCK_FILE: &str = "plugins.lock.lock";
const MAX_BYTES: u64 = 512 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceKind {
    Git,
    Local,
    Archive,
}

impl SourceKind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Git => "git",
            Self::Local => "local",
            Self::Archive => "archive",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text {
            "git" => Some(Self::Git),
            "local" => Some(Self::Local),
            "archive" => Some(Self::Archive),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Provenance {
    pub kind: SourceKind,
    /// Repository URL, folder path or archive path as the user gave it.
    pub origin: String,
    /// Branch or tag asked for (git).
    pub reference: Option<String>,
    /// Exact commit installed (git).
    pub commit: Option<String>,
    /// SHA-256 over the installed files.
    pub content_hash: String,
    pub version: String,
    pub installed_at: u64,
    /// The catalog it was installed from and how that catalog was trusted (`Acme (signed 1a2b3c4d)`).
    pub catalog: Option<String>,
}

pub fn load(data_dir: &Path) -> BTreeMap<String, Provenance> {
    let path = data_dir.join(FILE);
    let Ok(file) = fs::File::open(&path) else {
        return BTreeMap::new();
    };
    let mut raw = String::new();
    if file.take(MAX_BYTES + 1).read_to_string(&mut raw).is_err() || raw.len() as u64 > MAX_BYTES {
        return BTreeMap::new();
    }
    let Ok(Value::Object(object)) = serde_json::from_str::<Value>(&raw) else {
        lumen_core::fsutil::preserve_corrupt(&path);
        return BTreeMap::new();
    };
    let text = |entry: &Value, key: &str| entry.get(key).and_then(Value::as_str).map(str::to_owned);
    object
        .into_iter()
        .filter_map(|(id, entry)| {
            Some((
                id,
                Provenance {
                    kind: SourceKind::parse(entry.get("kind")?.as_str()?)?,
                    origin: text(&entry, "origin")?,
                    reference: text(&entry, "reference"),
                    commit: text(&entry, "commit"),
                    content_hash: text(&entry, "content_hash")?,
                    version: text(&entry, "version")?,
                    installed_at: entry
                        .get("installed_at")
                        .and_then(Value::as_u64)
                        .unwrap_or(0),
                    catalog: text(&entry, "catalog"),
                },
            ))
        })
        .collect()
}

fn update(
    data_dir: &Path,
    apply: impl FnOnce(&mut BTreeMap<String, Provenance>),
) -> Result<(), String> {
    fs::create_dir_all(data_dir).map_err(|err| format!("create the data folder: {err}"))?;
    let _lock =
        lumen_core::fsutil::FileLock::acquire(&data_dir.join(LOCK_FILE), Duration::from_secs(3))
            .ok_or("the plugin lock file is held by another Lumen process")?;
    let mut entries = load(data_dir);
    apply(&mut entries);
    let mut object = Map::new();
    for (id, entry) in &entries {
        object.insert(
            id.clone(),
            json!({
                "kind": entry.kind.name(), "origin": entry.origin, "reference": entry.reference, "commit": entry.commit,
                "content_hash": entry.content_hash, "version": entry.version, "installed_at": entry.installed_at,
                "catalog": entry.catalog,
            }),
        );
    }
    let body = serde_json::to_string_pretty(&Value::Object(object))
        .map_err(|err| format!("encode lock: {err}"))?;
    lumen_core::fsutil::write_atomic(&data_dir.join(FILE), body)
        .map_err(|err| format!("write lock: {err}"))
}

pub fn record(data_dir: &Path, id: &str, provenance: Provenance) -> Result<(), String> {
    let id = id.to_owned();
    update(data_dir, move |entries| {
        entries.insert(id, provenance);
    })
}

pub fn forget(data_dir: &Path, id: &str) -> Result<(), String> {
    let id = id.to_owned();
    update(data_dir, move |entries| {
        entries.remove(&id);
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_dir::TestDir;

    #[test]
    fn records_and_forgets() {
        let dir = TestDir::new("lock");
        let provenance = Provenance {
            kind: SourceKind::Git,
            origin: "https://git.acme.dev/a/b".into(),
            reference: Some("v1".into()),
            commit: Some("abc123".into()),
            content_hash: "h".into(),
            version: "1.0.0".into(),
            installed_at: 5,
            catalog: Some("Acme (signed)".into()),
        };
        assert!(record(&dir, "p", provenance.clone()).is_ok());
        assert_eq!(load(&dir).get("p"), Some(&provenance));
        assert!(forget(&dir, "p").is_ok());
        assert!(load(&dir).is_empty());
    }
}
