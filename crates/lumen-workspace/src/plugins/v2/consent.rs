//! Per-plugin consent, stored in `<data>/plugin-consent.json`. A grant binds three things: the
//! plugin's content hash (every file in its directory), the fingerprint of the capability set it
//! declared, and the subset the user ticked. It also names that the user let the plugin stop tool
//! calls. Any change to the files, the declared capabilities or that ability makes the grant stale,
//! so an update can never inherit consent it did not earn.

use super::caps::{Capability, fingerprint};
use super::contrib::OnError;
use super::manifest::ManifestV2;
use super::profile::Profile;
use crate::plugins::Plugin;
use crate::plugins::key::{self, Origin, PluginKey};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The record, in two copies so that one damaged file forgets nothing.
pub const FILE: &str = "plugin-consent.json";
pub const BACKUP: &str = "plugin-consent.backup.json";
const LOCK_FILE: &str = "plugin-consent.lock";
const MAX_BYTES: u64 = 512 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub content_hash: String,
    pub fingerprint: String,
    /// Which files were programs; `None` in a record from before that was kept.
    pub programs: Option<String>,
    /// The level of the sandbox then; `None` in a record from before that was kept.
    pub sandbox: Option<String>,
    pub granted: Vec<String>,
    /// The user let the plugin judge tool calls (`stops_tool_calls` in the file).
    pub judge: Option<Judge>,
    pub at: u64,
}

/// The consent to judge tool calls.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Judge {
    pub on_error: OnError,
}

impl Judge {
    fn from_json(value: &Value) -> Self {
        // A value that cannot be read is the stricter one.
        let on_error = value
            .get("on_error")
            .and_then(Value::as_str)
            .and_then(OnError::parse);
        Self {
            on_error: on_error.unwrap_or(OnError::Deny),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stale {
    /// A file in the plugin changed since the grant.
    Content,
    /// The manifest now asks for a different capability set, or to stop tool calls.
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
    /// This state unless other files are programs than when the user allowed `record`.
    pub(crate) fn with_programs(self, record: Option<&Record>, programs: &str) -> Self {
        let known = record.and_then(|record| record.programs.as_deref());
        if matches!(self, Self::Granted(_)) && known.is_some_and(|known| known != programs) {
            Self::Stale(Stale::Content)
        } else {
            self
        }
    }

    /// May the plugin's contributions run?
    pub fn is_active(&self) -> bool {
        matches!(self, Self::NotRequired | Self::Granted(_))
    }
}

pub type Records = BTreeMap<PluginKey, Record>;

/// The record exists and neither copy can be read, so nobody can say which plugins may stop a call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Damaged;

impl fmt::Display for Damaged {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "the record of what you allowed your plugins ({FILE}) cannot be read. {}",
            ways_out(None)
        )
    }
}

/// How the person ends the say of the plugin `name`, or clears the whole record. Every refusal
/// for want of an answer ends with it.
#[must_use]
pub(crate) fn ways_out(name: Option<&str>) -> String {
    let (does, name) = match name {
        Some(name) => ("take its say away", name),
        None => (
            "clear the record, after which every plugin asks again",
            "all",
        ),
    };
    let quoted = name.replace('\'', r"'\''");
    format!(
        "To {does}, use `/plugins untrust {name}` in Lumen, or at a terminal while no Lumen window \
         is open `lumen plugin untrust '{quoted}'`"
    )
}

fn record_from(entry: &Map<String, Value>) -> Option<Record> {
    let text = |name: &str| Some(entry.get(name)?.as_str()?.to_owned());
    let granted = entry.get("granted")?.as_array()?;
    Some(Record {
        content_hash: text("content_hash")?,
        fingerprint: text("fingerprint")?,
        programs: text("programs"),
        sandbox: text("sandbox"),
        granted: granted
            .iter()
            .filter_map(|item| item.as_str().map(str::to_owned))
            .collect(),
        judge: entry.get("stops_tool_calls").map(Judge::from_json),
        at: entry.get("at").and_then(Value::as_u64).unwrap_or(0),
    })
}

/// Where a plugin with a record from before origins were kept comes from. Only one that judges
/// calls has to be found without its folder at hand; any other is known by its content.
fn origin_of_old(data_dir: &Path, id: &str, entry: &Map<String, Value>) -> Origin {
    let Some(judge) = entry.get("stops_tool_calls") else {
        return Origin::Unknown;
    };
    if let Some(repo) = judge.get("repo").and_then(Value::as_str) {
        return Origin::Repo(PathBuf::from(repo));
    }
    let listed = |path: &String| Path::new(path).file_name().is_some_and(|name| name == id);
    if !data_dir.join("plugins").join(id).exists()
        && crate::plugins::load_dev_paths(data_dir).iter().any(listed)
    {
        Origin::Dev
    } else {
        Origin::Data
    }
}

/// One copy of the record with whether every running watch knows it; `Ok(None)` when it was never
/// written.
fn read_copy(data_dir: &Path, name: &str) -> Result<Option<(Records, bool)>, Damaged> {
    let path = data_dir.join(name);
    let file = match lumen_common::scratch::open_regular(&path) {
        Ok(file) => file,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(Damaged),
    };
    let mut raw = String::new();
    if file.take(MAX_BYTES + 1).read_to_string(&mut raw).is_err() || raw.len() as u64 > MAX_BYTES {
        return Err(Damaged);
    }
    let sound = lumen_common::guarded::agrees(&path, Some(raw.as_bytes()));
    let value = serde_json::from_str(&raw).map_err(|_damage| Damaged)?;
    let mut records = Records::new();
    // One entry that cannot be read may be the one that stops calls.
    for (key, entry) in key::entries(value).ok_or(Damaged)? {
        let mut key = key.ok_or(Damaged)?;
        if key.origin == Origin::Unknown {
            key.origin = origin_of_old(data_dir, &key.id, &entry);
        }
        records.insert(key, record_from(&entry).ok_or(Damaged)?);
    }
    Ok(Some((records, sound)))
}

/// What the user allowed, from the first copy that can be read.
///
/// # Errors
/// A record exists and no copy of it can be read.
pub fn load(data_dir: &Path) -> Result<Records, Damaged> {
    load_seen(data_dir).map(|(records, _)| records)
}

/// [`load`], and whether no running watch sees a change in what the records were read from.
fn load_seen(data_dir: &Path) -> Result<(Records, bool), Damaged> {
    let first = read_copy(data_dir, FILE);
    if let Ok(Some(seen)) = first {
        return Ok(seen);
    }
    // A first copy that was there before and is missing or damaged now is a change too.
    let known = lumen_common::guarded::agrees(&data_dir.join(FILE), None);
    match (first, read_copy(data_dir, BACKUP)) {
        (_, Ok(Some((records, sound)))) => Ok((records, sound && known)),
        (Ok(None), Ok(None)) => {
            let sound = known && lumen_common::guarded::agrees(&data_dir.join(BACKUP), None);
            Ok((Records::new(), sound))
        }
        _ => Err(Damaged),
    }
}

/// The record of the plugin `key` whose content is `content_hash`. One that does not tell its
/// origin counts for the content it was given to.
pub(crate) fn record_of<'a>(
    records: &'a Records,
    key: &PluginKey,
    content_hash: &str,
) -> Option<&'a Record> {
    let old = || {
        records
            .get(&key.unknown())
            .filter(|record| record.content_hash == content_hash)
    };
    records.get(key).or_else(old)
}

/// Whether the user let the plugin `key` judge tool calls. A record that cannot be read may say so.
#[must_use]
pub fn may_judge(data_dir: &Path, key: &PluginKey) -> bool {
    load(data_dir).map_or(true, |records| {
        records
            .get(key)
            .is_some_and(|record| record.judge.is_some())
    })
}

/// `sound`: what a person chose and nothing that a running watch sees as a change.
fn save(data_dir: &Path, records: &Records, sound: bool) -> Result<(), String> {
    let entries = records.iter().map(|(key, record)| {
        let mut entry = json!({"content_hash": record.content_hash, "fingerprint": record.fingerprint, "granted": record.granted, "at": record.at});
        if let Some(programs) = &record.programs {
            entry["programs"] = json!(programs);
        }
        if let Some(sandbox) = &record.sandbox {
            entry["sandbox"] = json!(sandbox);
        }
        if let Some(judge) = &record.judge {
            entry["stops_tool_calls"] = json!({"on_error": judge.on_error.name()});
        }
        (key, entry)
    });
    let body = serde_json::to_string_pretty(&key::file(entries))
        .map_err(|err| format!("encode consent: {err}"))?;
    for name in [FILE, BACKUP] {
        let path = data_dir.join(name);
        // A copy that cannot be read is kept aside before it is replaced.
        if read_copy(data_dir, name).is_err() {
            lumen_core::fsutil::preserve_corrupt(&path);
        }
        lumen_common::guarded::write(&path, body.as_bytes(), sound, || {
            lumen_core::fsutil::write_private(&path, &body)
        })
        .map_err(|err| format!("write consent: {err}"))?;
    }
    Ok(())
}

fn locked<T>(data_dir: &Path, apply: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    fs::create_dir_all(data_dir).map_err(|err| format!("create the data folder: {err}"))?;
    let _lock =
        lumen_core::fsutil::FileLock::acquire(&data_dir.join(LOCK_FILE), Duration::from_secs(3))
            .ok_or("consent is locked by another Lumen process")?;
    apply()
}

fn update(data_dir: &Path, apply: impl FnOnce(&mut Records)) -> Result<(), String> {
    locked(data_dir, || {
        let (mut records, sound) = load_seen(data_dir).map_err(|err| err.to_string())?;
        apply(&mut records);
        save(data_dir, &records, sound)
    })
}

/// Withdraw every consent, also when the record cannot be read; such a record is kept aside.
pub fn revoke_all(data_dir: &Path) -> Result<(), String> {
    locked(data_dir, || save(data_dir, &Records::new(), true))
}

/// Allow `plugin` as it is on disk: everything its manifest declares.
pub fn grant_plugin(data_dir: &Path, plugin: &Plugin) -> Result<(), String> {
    let Some(v2) = &plugin.v2 else {
        return Err("only a format-2 plugin asks for consent".into());
    };
    let record = record_for(&v2.manifest, &plugin.manifest_hash, None);
    let programs = Some(v2.programs.clone());
    let sandbox = (v2.manifest.profile == Profile::Command)
        .then(|| super::sandbox::detect().level.to_owned());
    let record = Record {
        programs,
        sandbox,
        ..record
    };
    store(data_dir, plugin.key(), record)
}

/// The grant for `manifest` at `content_hash`. `granted` lists the capabilities (canonical form)
/// to allow; `None` grants everything the manifest declares.
fn record_for(manifest: &ManifestV2, content_hash: &str, granted: Option<&[String]>) -> Record {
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
    Record {
        content_hash: content_hash.to_owned(),
        fingerprint: fingerprint(&manifest.capabilities),
        programs: None,
        sandbox: None,
        granted: chosen,
        judge: manifest.judges_calls().map(|on_error| Judge { on_error }),
        at: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs()),
    }
}

fn store(data_dir: &Path, key: PluginKey, record: Record) -> Result<(), String> {
    update(data_dir, move |records| {
        // The same consent, from before its origin was kept.
        let old = key.unknown();
        if records
            .get(&old)
            .is_some_and(|known| known.content_hash == record.content_hash)
        {
            records.remove(&old);
        }
        records.insert(key, record);
    })
}

/// Withdraw consent (`untrust`, uninstall).
pub fn revoke(data_dir: &Path, key: &PluginKey) -> Result<(), String> {
    update(data_dir, |records| {
        if records.remove(key).is_none() {
            records.remove(&key.unknown());
        }
    })
}

/// Where does `manifest` at `content_hash` stand against the stored `record`?
pub fn evaluate(
    manifest: &ManifestV2,
    content_hash: &str,
    record: Option<&Record>,
) -> ConsentState {
    // A plugin that was allowed to judge calls does not get rid of that by asking for nothing.
    if manifest.profile == Profile::Data && record.is_none_or(|record| record.judge.is_none()) {
        return ConsentState::NotRequired;
    }
    let Some(record) = record else {
        return ConsentState::Missing;
    };
    if record.content_hash != content_hash {
        return ConsentState::Stale(Stale::Content);
    }
    if record.fingerprint != fingerprint(&manifest.capabilities)
        || record.judge.as_ref().map(|judge| judge.on_error) != manifest.judges_calls()
    {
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

    fn grant(
        data_dir: &Path,
        manifest: &ManifestV2,
        content_hash: &str,
        granted: Option<&[String]>,
        key: PluginKey,
    ) -> Result<(), String> {
        store(data_dir, key, record_for(manifest, content_hash, granted))
    }

    #[test]
    fn grant_binds_content_and_capabilities() {
        let dir = TestDir::new("consent");
        let caps = json!(["storage:own", {"kind": "net:fetch", "hosts": ["a.dev"]}]);
        let m = manifest(caps, "command");
        assert_eq!(evaluate(&m, "h1", None), ConsentState::Missing);
        assert!(grant(&dir, &m, "h1", None, PluginKey::data("p")).is_ok());
        let records = load(&dir).unwrap_or_default();
        let state = evaluate(&m, "h1", records.get(&PluginKey::data("p")));
        assert!(
            matches!(&state, ConsentState::Granted(granted) if granted.len() == 2),
            "{state:?}"
        );
        assert_eq!(
            evaluate(&m, "h2", records.get(&PluginKey::data("p"))),
            ConsentState::Stale(Stale::Content)
        );
        let wider = manifest(
            json!(["storage:own", {"kind": "net:fetch", "hosts": ["a.dev", "b.dev"]}]),
            "command",
        );
        assert_eq!(
            evaluate(&wider, "h1", records.get(&PluginKey::data("p"))),
            ConsentState::Stale(Stale::Capabilities)
        );
        assert!(revoke(&dir, &PluginKey::data("p")).is_ok());
        assert_eq!(
            evaluate(
                &m,
                "h1",
                load(&dir).unwrap_or_default().get(&PluginKey::data("p"))
            ),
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
        assert!(grant(&dir, &m, "h", Some(&only_storage), PluginKey::data("p")).is_ok());
        let ConsentState::Granted(granted) = evaluate(
            &m,
            "h",
            load(&dir).unwrap_or_default().get(&PluginKey::data("p")),
        ) else {
            panic!("granted");
        };
        assert_eq!(granted.len(), 1);
        assert_eq!(granted[0].kind.name(), "storage:own");
        // A scope the user never saw cannot be smuggled in through a forged canonical string.
        let forged = vec!["{\"hosts\":[\"evil.dev\"],\"kind\":\"net:fetch\"}".to_owned()];
        assert!(grant(&dir, &m, "h", Some(&forged), PluginKey::data("p")).is_ok());
        let ConsentState::Granted(granted) = evaluate(
            &m,
            "h",
            load(&dir).unwrap_or_default().get(&PluginKey::data("p")),
        ) else {
            panic!("granted");
        };
        assert!(granted.is_empty());
    }

    #[test]
    fn a_plugin_allowed_to_judge_stays_bound_when_it_asks_for_nothing() {
        let data = manifest(json!([]), "data");
        let command = manifest(json!([]), "command");
        let mut record = record_for(&command, "h1", None);
        assert_eq!(
            evaluate(&data, "h2", Some(&record)),
            ConsentState::NotRequired
        );
        record.judge = Some(Judge {
            on_error: OnError::Pass,
        });
        let changed = evaluate(&data, "h2", Some(&record));
        assert_eq!(changed, ConsentState::Stale(Stale::Content));
        assert!(!evaluate(&data, "h1", Some(&record)).is_active());
    }

    #[test]
    fn a_grant_hides_no_change_of_a_running_call() {
        for name in [FILE, BACKUP] {
            let dir = TestDir::new("consent-hide");
            let m = manifest(json!([]), "command");
            let mut count = 0;
            let store = || {
                count += 1;
                let hash = format!("h{count}");
                assert!(grant(&dir, &m, &hash, None, PluginKey::data("p")).is_ok());
            };
            if name == FILE {
                lumen_common::testutil::assert_store_hides_no_change(&dir.join(name), store);
            } else {
                // Written from the first copy, so what was planted here is simply gone.
                let mut store = store;
                store();
                let watched = lumen_common::guarded::Watched::new(&dir.join(name));
                store();
                assert_eq!(watched.changed(), None);
            }
        }
    }

    #[test]
    fn the_ways_out_can_be_pasted() {
        let ways = ways_out(Some("repo:/it's here:judge"));
        assert!(ways.contains("`/plugins untrust repo:/it's here:judge`"));
        assert!(ways.ends_with(r"`lumen plugin untrust 'repo:/it'\''s here:judge'`"));
        assert!(
            Damaged
                .to_string()
                .ends_with("`lumen plugin untrust 'all'`")
        );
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
            assert!(grant(&dir, &c, "h", None, PluginKey::data("p")).is_ok());
            let mode = fs::metadata(dir.join(FILE)).map(|m| m.permissions().mode() & 0o777);
            assert_eq!(mode.ok(), Some(0o600));
        }
    }
}
