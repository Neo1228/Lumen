//! Per-plugin data: `storage` (JSON values), `secrets` (strings, owner-only file) and `settings`
//! (values for the plugin's declared settings). Everything lives under
//! `<data>/plugins-data/<id>/`, written atomically and bounded.
//!
//! Secrets are kept in an owner-only file (`0600` on Unix), not an OS keychain: `protection()`
//! reports that honestly so a plugin can decide whether it is good enough.

use super::contrib::{Setting, setting_value_ok};
use serde_json::{Map, Value};
use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const MAX_STORAGE_BYTES: usize = 1024 * 1024;
pub const MAX_VALUE_BYTES: usize = 64 * 1024;
pub const MAX_KEYS: usize = 512;
pub const MAX_SECRETS: usize = 64;
pub const MAX_SECRET_BYTES: usize = 4096;
const MAX_KEY_CHARS: usize = 128;
static LOCK: Mutex<()> = Mutex::new(());

pub type Res<T> = Result<T, String>;

#[derive(Clone, Debug)]
pub struct PluginStore {
    dir: PathBuf,
    max_keys: usize,
}

impl PluginStore {
    /// `data_dir` is the Lumen data directory; the plugin's folder is created on first write.
    pub fn new(data_dir: &Path, plugin_id: &str) -> Self {
        Self {
            dir: data_dir.join("plugins-data").join(plugin_id),
            max_keys: MAX_KEYS,
        }
    }

    /// The plugin's own data folder (the `plugin-data` file root).
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn read_map(&self, name: &str, cap: usize) -> Res<Map<String, Value>> {
        let path = self.dir.join(name);
        let Ok(file) = fs::File::open(&path) else {
            return Ok(Map::new());
        };
        let mut raw = String::new();
        file.take(cap as u64 + 1)
            .read_to_string(&mut raw)
            .map_err(|err| format!("cannot read {name}: {err}"))?;
        if raw.len() > cap {
            return Err(format!("{name} is larger than {} KiB", cap / 1024));
        }
        match serde_json::from_str::<Value>(&raw) {
            Ok(Value::Object(map)) => Ok(map),
            _ => {
                lumen_core::fsutil::preserve_corrupt(&path);
                Ok(Map::new())
            }
        }
    }

    /// Make the folder, for this user alone, before a sandbox is planned around it: one that is
    /// not there cannot be opened to the plugin.
    pub(super) fn prepare(&self) -> Res<()> {
        let failed = |err: std::io::Error| format!("cannot create the plugin data folder: {err}");
        if let Some(parent) = self.dir.parent() {
            fs::create_dir_all(parent).map_err(failed)?;
        }
        match lumen_common::scratch::create_folder(&self.dir) {
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                // Followed, a link would open another folder to the plugin.
                let meta = fs::symlink_metadata(&self.dir).map_err(failed)?;
                if meta.is_dir() {
                    Ok(())
                } else {
                    Err(format!("{} is not a folder", self.dir.display()))
                }
            }
            made => made.map_err(failed),
        }
    }

    fn write_map(&self, name: &str, map: &Map<String, Value>) -> Res<()> {
        self.prepare()?;
        let body = serde_json::to_string(map).map_err(|err| err.to_string())?;
        lumen_core::fsutil::write_private(&self.dir.join(name), body)
            .map_err(|err| format!("cannot write {name}: {err}"))
    }

    fn with<T>(&self, apply: impl FnOnce() -> T) -> T {
        let _guard = LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        apply()
    }

    fn key(key: &str) -> Res<()> {
        if key.is_empty()
            || key.chars().count() > MAX_KEY_CHARS
            || key.chars().any(char::is_control)
        {
            return Err(format!("keys are 1-{MAX_KEY_CHARS} printable characters"));
        }
        Ok(())
    }

    pub fn storage_get(&self, key: &str) -> Res<Option<Value>> {
        Self::key(key)?;
        self.with(|| {
            Ok(self
                .read_map("storage.json", MAX_STORAGE_BYTES * 2)?
                .get(key)
                .cloned())
        })
    }

    pub fn storage_set(&self, key: &str, value: Value) -> Res<()> {
        Self::key(key)?;
        if value.to_string().len() > MAX_VALUE_BYTES {
            return Err(format!(
                "a stored value is limited to {} KiB",
                MAX_VALUE_BYTES / 1024
            ));
        }
        self.with(|| {
            let mut map = self.read_map("storage.json", MAX_STORAGE_BYTES * 2)?;
            if !map.contains_key(key) && map.len() >= self.max_keys {
                return Err(format!("storage is limited to {} keys", self.max_keys));
            }
            map.insert(key.to_owned(), value);
            if Value::Object(map.clone()).to_string().len() > MAX_STORAGE_BYTES {
                return Err(format!(
                    "storage is limited to {} KiB",
                    MAX_STORAGE_BYTES / 1024
                ));
            }
            self.write_map("storage.json", &map)
        })
    }

    pub fn storage_delete(&self, key: &str) -> Res<bool> {
        Self::key(key)?;
        self.with(|| {
            let mut map = self.read_map("storage.json", MAX_STORAGE_BYTES * 2)?;
            let had = map.remove(key).is_some();
            if had {
                self.write_map("storage.json", &map)?;
            }
            Ok(had)
        })
    }

    pub fn storage_keys(&self) -> Res<Vec<String>> {
        self.with(|| {
            Ok(self
                .read_map("storage.json", MAX_STORAGE_BYTES * 2)?
                .keys()
                .cloned()
                .collect())
        })
    }

    pub fn secret_get(&self, key: &str) -> Res<Option<String>> {
        Self::key(key)?;
        self.with(|| {
            Ok(self
                .read_map("secrets.json", MAX_SECRETS * MAX_SECRET_BYTES * 2)?
                .get(key)
                .and_then(Value::as_str)
                .map(str::to_owned))
        })
    }

    pub fn secret_set(&self, key: &str, value: &str) -> Res<()> {
        Self::key(key)?;
        if value.len() > MAX_SECRET_BYTES {
            return Err(format!("a secret is limited to {MAX_SECRET_BYTES} bytes"));
        }
        self.with(|| {
            let mut map = self.read_map("secrets.json", MAX_SECRETS * MAX_SECRET_BYTES * 2)?;
            if !map.contains_key(key) && map.len() >= MAX_SECRETS {
                return Err(format!("at most {MAX_SECRETS} secrets"));
            }
            map.insert(key.to_owned(), Value::String(value.to_owned()));
            self.write_map("secrets.json", &map)
        })
    }

    pub fn secret_delete(&self, key: &str) -> Res<bool> {
        Self::key(key)?;
        self.with(|| {
            let mut map = self.read_map("secrets.json", MAX_SECRETS * MAX_SECRET_BYTES * 2)?;
            let had = map.remove(key).is_some();
            if had {
                self.write_map("secrets.json", &map)?;
            }
            Ok(had)
        })
    }

    /// How secrets are protected here, for `secrets.protection`.
    pub fn protection() -> &'static str {
        if cfg!(unix) {
            "private-file"
        } else {
            "user-profile-file"
        }
    }

    /// Stored value, or the declared default, of one declared setting.
    pub fn setting_get(&self, declared: &[Setting], key: &str) -> Res<Option<Value>> {
        let setting = declared
            .iter()
            .find(|setting| setting.key == key)
            .ok_or_else(|| format!("\"{key}\" is not a setting this plugin declares"))?;
        let stored = self.with(|| self.read_map("settings.json", MAX_VALUE_BYTES * 64))?;
        Ok(stored
            .get(key)
            .cloned()
            .filter(|value| setting_value_ok(&setting.ty, &setting.options, value))
            .or_else(|| setting.default.clone()))
    }

    /// Store a value for a declared setting after checking type, enum and limits. `null` resets it.
    pub fn setting_set(&self, declared: &[Setting], key: &str, value: Value) -> Res<()> {
        let setting = declared
            .iter()
            .find(|setting| setting.key == key)
            .ok_or_else(|| format!("\"{key}\" is not a setting this plugin declares"))?;
        if !value.is_null() && !setting_value_ok(&setting.ty, &setting.options, &value) {
            return Err(format!(
                "the value does not fit setting \"{key}\" (type, allowed values or limits)"
            ));
        }
        self.with(|| {
            let mut map = self.read_map("settings.json", MAX_VALUE_BYTES * 64)?;
            if value.is_null() {
                map.remove(key);
            } else {
                map.insert(key.to_owned(), value);
            }
            self.write_map("settings.json", &map)
        })
    }

    /// Delete everything the plugin stored (uninstall).
    pub fn wipe(&self) -> Res<()> {
        match fs::remove_dir_all(&self.dir) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(format!("cannot remove the plugin data folder: {err}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::v2::contrib::SettingType;
    use lumen_common::testutil::TestDir;
    use serde_json::json;

    #[test]
    fn storage_round_trips_with_limits() {
        let dir = TestDir::new("store");
        let mut store = PluginStore::new(&dir, "p");
        store.max_keys = 8;
        assert_eq!(store.storage_get("a"), Ok(None));
        assert!(store.storage_set("a", json!({"n": 1})).is_ok());
        assert_eq!(store.storage_get("a"), Ok(Some(json!({"n": 1}))));
        assert_eq!(store.storage_keys(), Ok(vec!["a".to_owned()]));
        assert_eq!(store.storage_delete("a"), Ok(true));
        assert_eq!(store.storage_delete("a"), Ok(false));
        assert!(store.storage_set("", json!(1)).is_err());
        assert!(
            store
                .storage_set("big", json!("x".repeat(MAX_VALUE_BYTES)))
                .is_err()
        );
        for i in 0..8 {
            assert!(store.storage_set(&format!("k{i}"), json!(i)).is_ok());
        }
        assert!(store.storage_set("one-more", json!(1)).is_err());
    }

    #[test]
    fn secrets_are_private_and_bounded() {
        let dir = TestDir::new("secrets");
        let store = PluginStore::new(&dir, "p");
        assert!(store.secret_set("token", "s3cret").is_ok());
        assert_eq!(store.secret_get("token"), Ok(Some("s3cret".into())));
        assert!(
            store
                .secret_set("t", &"x".repeat(MAX_SECRET_BYTES + 1))
                .is_err()
        );
        assert_eq!(store.secret_delete("token"), Ok(true));
        assert_eq!(store.secret_get("token"), Ok(None));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            assert!(store.secret_set("k", "v").is_ok());
            let mode = fs::metadata(store.dir().join("secrets.json"))
                .map(|m| m.permissions().mode() & 0o777);
            assert_eq!(mode.ok(), Some(0o600));
        }
        // Other plugins never see them.
        let other = PluginStore::new(&dir, "q");
        assert_eq!(other.secret_get("k"), Ok(None));
    }

    #[test]
    fn settings_validate_against_declarations() {
        let dir = TestDir::new("settings");
        let store = PluginStore::new(&dir, "p");
        let declared = vec![Setting {
            key: "level".into(),
            title: "Level".into(),
            description: String::new(),
            ty: SettingType::Number {
                min: Some(1.0),
                max: Some(3.0),
                integer: true,
            },
            default: Some(json!(2)),
            options: vec![],
            placeholder: String::new(),
        }];
        assert_eq!(store.setting_get(&declared, "level"), Ok(Some(json!(2))));
        assert!(store.setting_set(&declared, "level", json!(3)).is_ok());
        assert_eq!(store.setting_get(&declared, "level"), Ok(Some(json!(3))));
        assert!(store.setting_set(&declared, "level", json!(9)).is_err());
        assert!(store.setting_set(&declared, "nope", json!(1)).is_err());
        assert!(store.setting_set(&declared, "level", Value::Null).is_ok());
        assert_eq!(store.setting_get(&declared, "level"), Ok(Some(json!(2))));
    }
}
