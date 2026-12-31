//! Where connector tokens live. The trait is deliberately small so a platform keychain can
//! replace the file store without touching the connectors. The app uses
//! [`KeychainSecretStore`]: the OS credential store (the `0600` fallback file only when none is
//! usable), with a one-time move of the older plaintext `bots/secrets.json` into it.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use lumen_common::secrets::SecretStore as CommonStore;

/// Service name every bot secret is stored under.
pub const SERVICE: &str = "lumen.bots";

/// A secret could not be read or written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecretError(pub String);

impl fmt::Display for SecretError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SecretError {}

/// Key/value storage for secrets, addressed by `(service, account)`.
pub trait SecretStore: Send + Sync + fmt::Debug {
    /// The stored value, `None` when nothing is stored.
    ///
    /// # Errors
    /// Fails when the backing storage cannot be read.
    fn get(&self, service: &str, account: &str) -> Result<Option<String>, SecretError>;
    /// Store `value`, replacing any previous one.
    ///
    /// # Errors
    /// Fails when the backing storage cannot be written.
    fn put(&self, service: &str, account: &str, value: &str) -> Result<(), SecretError>;
    /// Remove the entry; removing a missing entry succeeds.
    ///
    /// # Errors
    /// Fails when the backing storage cannot be written.
    fn delete(&self, service: &str, account: &str) -> Result<(), SecretError>;
    /// Whether a non-empty secret is stored. Cheap enough to call while drawing; the default
    /// reads the value.
    fn has(&self, service: &str, account: &str) -> bool {
        self.get(service, account)
            .ok()
            .flatten()
            .is_some_and(|value| !value.is_empty())
    }
}

/// The account name for one secret field of one bot connector.
#[must_use]
pub fn account(bot_id: &str, connector: &str, field: &str) -> String {
    format!("{bot_id}:{connector}:{field}")
}

fn entry_key(service: &str, account: &str) -> String {
    format!("{service}\u{1f}{account}")
}

/// A JSON file readable only by its owner (`0600`), rewritten atomically on every change.
pub struct FileSecretStore {
    path: PathBuf,
    guard: Mutex<()>,
}

impl fmt::Debug for FileSecretStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FileSecretStore")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

impl FileSecretStore {
    /// A store backed by `path` (created on the first `put`).
    #[must_use]
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            guard: Mutex::new(()),
        }
    }

    pub(crate) fn load(&self) -> Result<BTreeMap<String, String>, SecretError> {
        match std::fs::read_to_string(&self.path) {
            Ok(text) if text.trim().is_empty() => Ok(BTreeMap::new()),
            Ok(text) => serde_json::from_str(&text)
                .map_err(|err| SecretError(format!("secret file is not valid JSON: {err}"))),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
            Err(err) => Err(SecretError(format!("cannot read secret file: {err}"))),
        }
    }

    fn save(&self, map: &BTreeMap<String, String>) -> Result<(), SecretError> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|err| SecretError(format!("cannot create secret folder: {err}")))?;
        }
        let text = serde_json::to_string_pretty(map)
            .map_err(|err| SecretError(format!("cannot encode secrets: {err}")))?;
        lumen_core::fsutil::write_private(&self.path, text)
            .map_err(|err| SecretError(format!("cannot write secret file: {err}")))
    }

    fn locked(&self) -> Result<std::sync::MutexGuard<'_, ()>, SecretError> {
        self.guard
            .lock()
            .map_err(|_| SecretError("secret store lock poisoned".to_owned()))
    }
}

impl SecretStore for FileSecretStore {
    fn get(&self, service: &str, account: &str) -> Result<Option<String>, SecretError> {
        let _guard = self.locked()?;
        Ok(self.load()?.get(&entry_key(service, account)).cloned())
    }

    fn put(&self, service: &str, account: &str, value: &str) -> Result<(), SecretError> {
        let _guard = self.locked()?;
        let mut map = self.load()?;
        map.insert(entry_key(service, account), value.to_owned());
        self.save(&map)
    }

    fn delete(&self, service: &str, account: &str) -> Result<(), SecretError> {
        let _guard = self.locked()?;
        let mut map = self.load()?;
        if map.remove(&entry_key(service, account)).is_some() {
            self.save(&map)?;
        }
        Ok(())
    }
}

/// Bot secrets in the app's shared credential store (Keychain, Secret Service, Credential
/// Manager, else the `0600` file). The store opens on first use because opening probes the OS
/// tool; presence checks read only the names-only index and never start that probe.
pub struct KeychainSecretStore {
    data_dir: PathBuf,
    legacy: PathBuf,
    store: OnceLock<Arc<CommonStore>>,
}

impl fmt::Debug for KeychainSecretStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeychainSecretStore")
            .finish_non_exhaustive()
    }
}

fn keychain_account(service: &str, account: &str) -> String {
    format!("{service}:{account}")
}

impl KeychainSecretStore {
    /// A store in `data_dir`'s credential store; secrets of an earlier plaintext file at
    /// `legacy` are moved in on first use.
    #[must_use]
    pub fn new(data_dir: PathBuf, legacy: PathBuf) -> Self {
        Self {
            data_dir,
            legacy,
            store: OnceLock::new(),
        }
    }

    /// Like [`Self::new`] over an already opened store (tests, callers that probed already).
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn with_store(data_dir: PathBuf, legacy: PathBuf, store: Arc<CommonStore>) -> Self {
        let cell = OnceLock::new();
        let _ = cell.set(store);
        Self {
            data_dir,
            legacy,
            store: cell,
        }
    }

    fn store(&self) -> &Arc<CommonStore> {
        self.store.get_or_init(|| {
            let store = Arc::new(CommonStore::open(&self.data_dir));
            migrate_legacy(&store, &self.legacy);
            store
        })
    }
}

/// Move every entry of the plaintext file into `store`, then overwrite and remove the file.
/// The file stays when any entry could not be moved or verified.
pub fn migrate_legacy(store: &CommonStore, legacy: &Path) {
    if !legacy.exists() {
        return;
    }
    let Ok(entries) = FileSecretStore::new(legacy.to_path_buf()).load() else {
        return;
    };
    let mut moved_all = true;
    for (key, value) in entries {
        let Some((service, account)) = key.split_once('\u{1f}') else {
            moved_all = false;
            continue;
        };
        if value.is_empty() {
            continue;
        }
        let name = keychain_account(service, account);
        if matches!(store.get(&name), Ok(Some(_))) {
            continue;
        }
        let stored = store.put(&name, &value).is_ok()
            && store.get(&name).ok().flatten().as_deref() == Some(value.as_str());
        moved_all &= stored;
    }
    if moved_all {
        if let Ok(meta) = std::fs::metadata(legacy) {
            let blank = vec![0_u8; usize::try_from(meta.len()).unwrap_or(0)];
            let _ = std::fs::write(legacy, blank);
        }
        let _ = std::fs::remove_file(legacy);
    }
}

impl SecretStore for KeychainSecretStore {
    fn get(&self, service: &str, account: &str) -> Result<Option<String>, SecretError> {
        self.store()
            .get(&keychain_account(service, account))
            .map_err(|err| SecretError(err.to_string()))
    }

    fn put(&self, service: &str, account: &str, value: &str) -> Result<(), SecretError> {
        self.store()
            .put(&keychain_account(service, account), value)
            .map(|_| ())
            .map_err(|err| SecretError(err.to_string()))
    }

    fn delete(&self, service: &str, account: &str) -> Result<(), SecretError> {
        self.store()
            .delete(&keychain_account(service, account))
            .map_err(|err| SecretError(err.to_string()))
    }

    fn has(&self, service: &str, account: &str) -> bool {
        let name = keychain_account(service, account);
        if let Some(store) = self.store.get() {
            return store.list(&name).iter().any(|entry| entry.account == name);
        }
        // Not opened yet: the index lists names without probing the credential tool.
        let indexed = CommonStore::file_only(&self.data_dir)
            .list(&name)
            .iter()
            .any(|entry| entry.account == name);
        indexed
            || FileSecretStore::new(self.legacy.clone())
                .get(service, account)
                .ok()
                .flatten()
                .is_some_and(|value| !value.is_empty())
    }
}

/// Secrets held in memory only (tests and sessions that must not touch disk).
#[derive(Default)]
pub struct MemorySecretStore {
    map: Mutex<BTreeMap<String, String>>,
}

impl fmt::Debug for MemorySecretStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MemorySecretStore").finish_non_exhaustive()
    }
}

impl MemorySecretStore {
    fn with<T>(
        &self,
        run: impl FnOnce(&mut BTreeMap<String, String>) -> T,
    ) -> Result<T, SecretError> {
        self.map
            .lock()
            .map(|mut map| run(&mut map))
            .map_err(|_| SecretError("secret store lock poisoned".to_owned()))
    }
}

impl SecretStore for MemorySecretStore {
    fn get(&self, service: &str, account: &str) -> Result<Option<String>, SecretError> {
        self.with(|map| map.get(&entry_key(service, account)).cloned())
    }

    fn put(&self, service: &str, account: &str, value: &str) -> Result<(), SecretError> {
        self.with(|map| {
            map.insert(entry_key(service, account), value.to_owned());
        })
    }

    fn delete(&self, service: &str, account: &str) -> Result<(), SecretError> {
        self.with(|map| {
            map.remove(&entry_key(service, account));
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_common::testutil::TestDir;

    #[test]
    fn file_store_round_trips_and_is_private() {
        let dir = TestDir::new("secrets");
        let store = FileSecretStore::new(dir.join("sub/secrets.json"));
        assert_eq!(store.get(SERVICE, "a").expect("get"), None);
        store.put(SERVICE, "a", "token-1").expect("put");
        store.put(SERVICE, "b", "token-2").expect("put");
        assert_eq!(
            store.get(SERVICE, "a").expect("get").as_deref(),
            Some("token-1")
        );
        store.delete(SERVICE, "a").expect("delete");
        store.delete(SERVICE, "a").expect("delete twice");
        assert_eq!(store.get(SERVICE, "a").expect("get"), None);
        assert_eq!(
            store.get(SERVICE, "b").expect("get").as_deref(),
            Some("token-2")
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.join("sub/secrets.json"))
                .expect("meta")
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[test]
    fn plaintext_secrets_move_to_the_shared_store_and_the_file_is_removed() {
        let dir = TestDir::new("secrets-migrate");
        let legacy = dir.join("bots/secrets.json");
        let old = FileSecretStore::new(legacy.clone());
        old.put(SERVICE, "bot1:telegram:token", "tok-1")
            .expect("put");
        old.put(SERVICE, "bot1:slack:app_token", "tok-2")
            .expect("put");
        let kept = KeychainSecretStore::new(dir.to_path_buf(), legacy.clone());
        assert!(
            kept.has(SERVICE, "bot1:telegram:token"),
            "found before the move"
        );
        let shared = Arc::new(CommonStore::file_only(&dir));
        let store =
            KeychainSecretStore::with_store(dir.to_path_buf(), legacy.clone(), Arc::clone(&shared));
        migrate_legacy(&shared, &legacy);
        assert!(!legacy.exists(), "plaintext file removed");
        assert_eq!(
            store
                .get(SERVICE, "bot1:telegram:token")
                .expect("get")
                .as_deref(),
            Some("tok-1")
        );
        assert!(store.has(SERVICE, "bot1:slack:app_token"));
        store
            .delete(SERVICE, "bot1:slack:app_token")
            .expect("delete");
        assert!(!store.has(SERVICE, "bot1:slack:app_token"));
    }

    #[test]
    fn debug_output_never_holds_a_secret() {
        let store = MemorySecretStore::default();
        store.put(SERVICE, "a", "super-secret").expect("put");
        assert!(!format!("{store:?}").contains("super-secret"));
    }

    #[test]
    fn corrupt_file_is_an_error_not_a_silent_reset() {
        let dir = TestDir::new("secrets-bad");
        let path = dir.join("s.json");
        std::fs::write(&path, "{not json").expect("write");
        let store = FileSecretStore::new(path);
        assert!(store.get(SERVICE, "a").is_err());
        assert!(store.put(SERVICE, "a", "x").is_err());
    }
}
