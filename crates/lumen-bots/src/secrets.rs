//! Where connector tokens live. The app uses [`KeychainSecretStore`]: the OS credential store
//! (the `0600` fallback file only when none is usable). The trait is deliberately small, so tests
//! can hold secrets in memory.

use std::collections::BTreeMap;
use std::fmt;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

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

/// Bot secrets in the app's shared credential store (Keychain, Secret Service, Credential
/// Manager, else the `0600` file). The store opens on first use because opening probes the OS
/// tool; presence checks read only the names-only index and never start that probe.
pub struct KeychainSecretStore {
    data_dir: PathBuf,
    store: OnceLock<CommonStore>,
}

impl fmt::Debug for KeychainSecretStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeychainSecretStore")
            .finish_non_exhaustive()
    }
}

/// The account a bot secret has in the shared credential store.
fn keychain_account(service: &str, account: &str) -> String {
    format!("{service}:{account}")
}

impl KeychainSecretStore {
    /// A store in `data_dir`'s credential store.
    #[must_use]
    pub fn new(data_dir: PathBuf) -> Self {
        Self {
            data_dir,
            store: OnceLock::new(),
        }
    }

    /// Like [`Self::new`] over an already opened store (tests, callers that probed already).
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn with_store(data_dir: PathBuf, store: CommonStore) -> Self {
        Self {
            data_dir,
            store: OnceLock::from(store),
        }
    }

    fn store(&self) -> &CommonStore {
        self.store.get_or_init(|| CommonStore::open(&self.data_dir))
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
        let listed = |store: &CommonStore| store.list(&name).iter().any(|e| e.account == name);
        // Not opened yet: the index lists names without probing the credential tool.
        self.store
            .get()
            .map_or_else(|| listed(&CommonStore::file_only(&self.data_dir)), listed)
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
    fn a_bot_secret_is_listed_before_the_store_is_opened() {
        let dir = TestDir::new("secrets");
        let token = "bot1:telegram:token";
        let first =
            KeychainSecretStore::with_store(dir.to_path_buf(), CommonStore::file_only(&dir));
        assert!(!first.has(SERVICE, token));
        first.put(SERVICE, token, "tok-1").expect("put");
        assert!(first.has(SERVICE, token));
        let second = KeychainSecretStore::new(dir.to_path_buf());
        assert!(second.has(SERVICE, token));
        assert!(!second.has(SERVICE, "bot1:telegram"), "whole names only");
        assert_eq!(
            first.get(SERVICE, token).expect("get").as_deref(),
            Some("tok-1")
        );
        first.delete(SERVICE, token).expect("delete");
        assert!(!first.has(SERVICE, token));
    }

    /// The companion reads webhook secrets from the shared store under this name
    /// (`lumen-companion`, `pwa/webhook.rs`).
    #[test]
    fn a_webhook_secret_has_the_name_the_companion_reads() {
        let dir = TestDir::new("webhook-secret");
        let store =
            KeychainSecretStore::with_store(dir.to_path_buf(), CommonStore::file_only(&dir));
        let name = account("bot_1", "webhook", "hook_1");
        store.put(SERVICE, &name, "gh-secret").expect("put");
        let shared = CommonStore::file_only(&dir);
        let read = shared.get("lumen.bots:bot_1:webhook:hook_1").expect("get");
        assert_eq!(read.as_deref(), Some("gh-secret"));
    }

    #[test]
    fn debug_output_never_holds_a_secret() {
        let store = MemorySecretStore::default();
        store.put(SERVICE, "a", "super-secret").expect("put");
        assert!(!format!("{store:?}").contains("super-secret"));
    }
}
