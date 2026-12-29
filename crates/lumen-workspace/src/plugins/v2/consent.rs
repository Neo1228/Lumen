//! Per-plugin consent, stored in `<data>/plugin-consent.json`. A grant binds three things: the
//! plugin's content hash (every file in its directory), the fingerprint of the capability set it
//! declared, and the subset the user ticked. Any change to the files or the declared capabilities
//! makes the grant stale, so an update can never inherit consent it did not earn.

use super::caps::{Capability, fingerprint};
use super::manifest::ManifestV2;
use super::profile::Profile;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::io::Read as _;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const FILE: &str = "plugin-consent.json";
const LOCK_FILE: &str = "plugin-consent.lock";
const MAX_BYTES: u64 = 512 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub content_hash: String,
    pub fingerprint: String,
    pub granted: Vec<String>,
    pub at: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stale {
    /// A file in the plugin changed since the grant.
    Content,
    /// The manifest now asks for a different capability set.
    Capabilities,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConsentState {
    /// `data` plugins run nothing and ask nothing.
    NotRequired,
    Missing,
    Stale(Stale),
    /// The capabilities the user granted (a subset of what the manifest declares).
    Granted(Vec<Capability>),
}

impl ConsentState {
    /// May the plugin's contributions run?
    pub fn is_active(&self) -> bool {
        matches!(self, Self::NotRequired | Self::Granted(_))
    }
}

pub fn load(data_dir: &Path) -> BTreeMap<String, Record> {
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
    object
        .into_iter()
        .filter_map(|(id, entry)| {
            let granted = entry
                .get("granted")?
                .as_array()?
                .iter()
                .filter_map(|item| item.as_str().map(str::to_owned))
                .collect();
            Some((
                id,
                Record {
                    content_hash: entry.get("content_hash")?.as_str()?.to_owned(),
                    fingerprint: entry.get("fingerprint")?.as_str()?.to_owned(),
                    granted,
                    at: entry.get("at").and_then(Value::as_u64).unwrap_or(0),
                },
            ))
        })
        .collect()
}

fn save(data_dir: &Path, records: &BTreeMap<String, Record>) -> Result<(), String> {
    let mut object = Map::new();
    for (id, record) in records {
        object.insert(
            id.clone(),
            json!({"content_hash": record.content_hash, "fingerprint": record.fingerprint, "granted": record.granted, "at": record.at}),
        );
    }
    let body = serde_json::to_string_pretty(&Value::Object(object))
        .map_err(|err| format!("encode consent: {err}"))?;
    lumen_core::fsutil::write_private(&data_dir.join(FILE), body)
        .map_err(|err| format!("write consent: {err}"))
}

fn update(
    data_dir: &Path,
    apply: impl FnOnce(&mut BTreeMap<String, Record>),
) -> Result<(), String> {
    fs::create_dir_all(data_dir).map_err(|err| format!("create the data folder: {err}"))?;
    let _lock =
        lumen_core::fsutil::FileLock::acquire(&data_dir.join(LOCK_FILE), Duration::from_secs(3))
            .ok_or("consent is locked by another Lumen process")?;
    let mut records = load(data_dir);
    apply(&mut records);
    save(data_dir, &records)
}

/// Record a grant for `manifest` at `content_hash`. `granted` lists the capabilities (canonical
/// form) to allow; `None` grants everything the manifest declares.
pub fn grant(
    data_dir: &Path,
    manifest: &ManifestV2,
    content_hash: &str,
    granted: Option<&[String]>,
) -> Result<(), String> {
    let declared: Vec<String> = manifest
        .capabilities
        .iter()
        .map(Capability::canonical)
        .collect();
    let chosen: Vec<String> = match granted {
        None => declared,
        Some(list) => declared
            .into_iter()
            .filter(|canonical| list.contains(canonical))
            .collect(),
    };
    let record = Record {
        content_hash: content_hash.to_owned(),
        fingerprint: fingerprint(&manifest.capabilities),
        granted: chosen,
        at: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs()),
    };
    let id = manifest.id.clone();
    update(data_dir, move |records| {
        records.insert(id, record);
    })
}

/// Withdraw consent (`untrust`, uninstall).
pub fn revoke(data_dir: &Path, id: &str) -> Result<(), String> {
    let id = id.to_owned();
    update(data_dir, move |records| {
        records.remove(&id);
    })
}

/// Where does `manifest` at `content_hash` stand against the stored `record`?
pub fn evaluate(
    manifest: &ManifestV2,
    content_hash: &str,
    record: Option<&Record>,
) -> ConsentState {
    if manifest.profile == Profile::Data {
        return ConsentState::NotRequired;
    }
    let Some(record) = record else {
        return ConsentState::Missing;
    };
    if record.content_hash != content_hash {
        return ConsentState::Stale(Stale::Content);
    }
    if record.fingerprint != fingerprint(&manifest.capabilities) {
        return ConsentState::Stale(Stale::Capabilities);
    }
    ConsentState::Granted(
        manifest
            .capabilities
            .iter()
            .filter(|capability| record.granted.contains(&capability.canonical()))
            .cloned()
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::v2::manifest::parse_value;
    use lumen_common::testutil::TestDir;
    use serde_json::json;

    fn manifest(caps: Value, profile: &str) -> ManifestV2 {
        let value = json!({
            "manifestVersion": 2, "id": "p", "name": "P", "version": "1.0.0", "execution": profile,
            "engines": {"lumen": ">=0.1.0", "hostApi": "1.4"}, "main": {"program": "node"}, "capabilities": caps,
        });
        let mut value = value;
        if profile != "command" {
            value.as_object_mut().map(|m| m.remove("main"));
            value.as_object_mut().map(|m| m.remove("capabilities"));
        }
        parse_value(&value).unwrap_or_else(|err| panic!("{err}"))
    }

    #[test]
    fn grant_binds_content_and_capabilities() {
        let dir = TestDir::new("consent");
        let caps = json!(["storage:own", {"kind": "net:fetch", "hosts": ["a.dev"]}]);
        let m = manifest(caps.clone(), "command");
        assert_eq!(evaluate(&m, "h1", None), ConsentState::Missing);
        assert!(grant(&dir, &m, "h1", None).is_ok());
        let records = load(&dir);
        let state = evaluate(&m, "h1", records.get("p"));
        assert!(
            matches!(&state, ConsentState::Granted(granted) if granted.len() == 2),
            "{state:?}"
        );
        assert_eq!(
            evaluate(&m, "h2", records.get("p")),
            ConsentState::Stale(Stale::Content)
        );
        let wider = manifest(
            json!(["storage:own", {"kind": "net:fetch", "hosts": ["a.dev", "b.dev"]}]),
            "command",
        );
        assert_eq!(
            evaluate(&wider, "h1", records.get("p")),
            ConsentState::Stale(Stale::Capabilities)
        );
        assert!(revoke(&dir, "p").is_ok());
        assert_eq!(
            evaluate(&m, "h1", load(&dir).get("p")),
            ConsentState::Missing
        );
    }

    #[test]
    fn subset_grants_only_what_was_ticked() {
        let dir = TestDir::new("consent-subset");
        let m = manifest(
            json!(["storage:own", {"kind": "net:fetch", "hosts": ["a.dev"]}]),
            "command",
        );
        let only_storage = vec![m.capabilities[0].canonical()];
        assert!(grant(&dir, &m, "h", Some(&only_storage)).is_ok());
        let ConsentState::Granted(granted) = evaluate(&m, "h", load(&dir).get("p")) else {
            panic!("granted");
        };
        assert_eq!(granted.len(), 1);
        assert_eq!(granted[0].kind.name(), "storage:own");
        // A scope the user never saw cannot be smuggled in through a forged canonical string.
        let forged = vec!["{\"hosts\":[\"evil.dev\"],\"kind\":\"net:fetch\"}".to_owned()];
        assert!(grant(&dir, &m, "h", Some(&forged)).is_ok());
        let ConsentState::Granted(granted) = evaluate(&m, "h", load(&dir).get("p")) else {
            panic!("granted");
        };
        assert!(granted.is_empty());
    }

    #[test]
    fn data_plugins_need_no_consent_and_file_is_private() {
        let m = manifest(json!([]), "data");
        assert_eq!(evaluate(&m, "h", None), ConsentState::NotRequired);
        assert!(ConsentState::NotRequired.is_active() && !ConsentState::Missing.is_active());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let dir = TestDir::new("consent-mode");
            let c = manifest(json!(["storage:own"]), "command");
            assert!(grant(&dir, &c, "h", None).is_ok());
            let mode = fs::metadata(dir.join(FILE)).map(|m| m.permissions().mode() & 0o777);
            assert_eq!(mode.ok(), Some(0o600));
        }
    }
}
