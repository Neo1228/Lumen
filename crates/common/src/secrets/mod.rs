//! Secret storage: tokens and API keys live in the OS credential store when one is usable and in an
//! owner-only (`0600`) file otherwise. The file fallback is **not encrypted**; the Privacy pane says so.
//!
//! - macOS: Keychain via `security -i` (see [`native::KeychainBackend`]).
//! - Linux: Secret Service via `secret-tool`.
//! - Windows: Credential Manager via PowerShell.
//! - Anywhere else, or when the tool is missing/locked/headless: [`file::FileBackend`].
//!
//! The store keeps a names-only index (`secrets-index.json`, never values) so the UI can list what is
//! stored, and where, without touching the keychain. Config files reference a stored secret as
//! `secret:<account>`; [`resolve_reference`] turns such a reference into the value.
//!
//! Secrets are never logged: [`SecretError`] texts carry tool names and exit codes only.

mod compare;
mod file;
mod native;
pub mod outgoing;
mod plaintext;
pub mod scan;
mod value;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

pub use compare::constant_time_eq;
pub use file::FileBackend;
pub use native::{
    CommandOutput, CommandRunner, KeychainBackend, SecretToolBackend, SystemRunner,
    WindowsCredBackend,
};
pub use plaintext::{MigrationCandidate, MigrationReport, apply_migration, scan_provider_config};
pub use value::Secret;

/// Keychain service / attribute name every Lumen secret is filed under.
pub const SERVICE: &str = "lumen";
/// Prefix of a config value that points at a stored secret instead of holding it.
pub const REFERENCE_PREFIX: &str = "secret:";
/// Longest accepted account name, in bytes.
const MAX_ACCOUNT_BYTES: usize = 128;
/// Longest accepted secret, in bytes.
const MAX_SECRET_BYTES: usize = 16 * 1024;
/// Set to `file` to skip the OS credential store (headless machines, CI, tests).
pub const BACKEND_ENV: &str = "LUMEN_SECRET_BACKEND";
/// Name of the names-only index inside the data directory.
const INDEX_FILE: &str = "secrets-index.json";
/// Name of the fallback secrets file inside the data directory.
const FILE_NAME: &str = "secrets.json";

/// Why a secret operation failed. Never contains a secret value.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum SecretError {
    /// The account name or value is not acceptable.
    #[error("invalid secret: {0}")]
    Invalid(String),
    /// The backend cannot store this value.
    #[error("unsupported: {0}")]
    Unsupported(String),
    /// A credential-store tool failed or is missing.
    #[error("credential tool failed: {0}")]
    Tool(String),
    /// A storage file could not be written.
    #[error("secret storage failed: {0}")]
    Io(String),
    /// A storage file exists but cannot be read; it is left untouched.
    #[error("secret storage unreadable: {0}")]
    Unreadable(String),
}

/// One place secrets can be kept.
pub trait SecretBackend: Send + Sync + std::fmt::Debug {
    /// Human name for the Privacy pane.
    fn name(&self) -> &'static str;
    /// The secret for `account`, or `None` when absent.
    ///
    /// # Errors
    /// The store could not be queried.
    fn get(&self, account: &str) -> Result<Option<String>, SecretError>;
    /// Store (or replace) the secret for `account`.
    ///
    /// # Errors
    /// The store refused or could not be reached.
    fn put(&self, account: &str, secret: &str) -> Result<(), SecretError>;
    /// Remove the secret for `account` (absent is not an error).
    ///
    /// # Errors
    /// The store could not be reached.
    fn delete(&self, account: &str) -> Result<(), SecretError>;
}

/// Where one stored secret lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Location {
    /// The OS credential store.
    Native,
    /// The `0600` fallback file.
    File,
}

/// One row of [`StoreStatus::entries`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryInfo {
    /// Account name (never the value).
    pub account: String,
    /// Where it is kept.
    pub location: Location,
}

/// What the Privacy pane shows about secret storage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoreStatus {
    /// Name of the OS credential store in use, when there is one.
    pub native: Option<&'static str>,
    /// Path of the fallback file.
    pub file_path: PathBuf,
    /// The fallback file is owner-only (or the platform has no modes).
    pub file_owner_only: bool,
    /// Stored accounts and where each lives.
    pub entries: Vec<EntryInfo>,
    /// The last native failure that made a write fall back to the file.
    pub last_native_error: Option<String>,
}

impl StoreStatus {
    /// Entries in the OS credential store.
    #[must_use]
    pub fn native_count(&self) -> usize {
        self.entries
            .iter()
            .filter(|entry| entry.location == Location::Native)
            .count()
    }

    /// Entries in the unencrypted fallback file.
    #[must_use]
    pub fn file_count(&self) -> usize {
        self.entries.len() - self.native_count()
    }
}

/// Whether `account` is a legal account name: `[A-Za-z0-9._:@/-]`, 1..=128 bytes.
#[must_use]
pub fn valid_account(account: &str) -> bool {
    !account.is_empty()
        && account.len() <= MAX_ACCOUNT_BYTES
        && account.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b':' | b'@' | b'/' | b'-')
        })
}

fn validate(account: &str, secret: Option<&str>) -> Result<(), SecretError> {
    if !valid_account(account) {
        return Err(SecretError::Invalid("account name".into()));
    }
    if let Some(secret) = secret
        && (secret.is_empty() || secret.len() > MAX_SECRET_BYTES || secret.contains('\0'))
    {
        return Err(SecretError::Invalid("secret value".into()));
    }
    Ok(())
}

/// Secret store with a native backend (when usable) and the file fallback.
#[derive(Debug)]
pub struct SecretStore {
    native: Option<Box<dyn SecretBackend>>,
    file: FileBackend,
    index_path: PathBuf,
    last_native_error: Mutex<Option<String>>,
}

impl SecretStore {
    /// Open the store of `data_dir`, probing the OS credential tool once. Blocks on the probe
    /// process: call it off the UI thread.
    #[must_use]
    pub fn open(data_dir: &Path) -> Self {
        let chosen = crate::proc::login_env::var(BACKEND_ENV).unwrap_or_default();
        let chosen = chosen.trim();
        if chosen.eq_ignore_ascii_case("file")
            || (!chosen.eq_ignore_ascii_case("native") && under_test_harness())
        {
            return Self::file_only(data_dir);
        }
        let native = native_backend().filter(|backend| probe(backend.as_ref()));
        Self::with_backends(native, data_dir)
    }

    /// Store with explicit backends (tests, and callers that already probed).
    #[must_use]
    pub fn with_backends(native: Option<Box<dyn SecretBackend>>, data_dir: &Path) -> Self {
        Self {
            native,
            file: FileBackend::new(data_dir.join(FILE_NAME)),
            index_path: data_dir.join(INDEX_FILE),
            last_native_error: Mutex::new(None),
        }
    }

    /// A store that only uses the file fallback.
    #[must_use]
    pub fn file_only(data_dir: &Path) -> Self {
        Self::with_backends(None, data_dir)
    }

    /// Only a missing index is empty: any other failure leaves the file as it is, since writing
    /// over it would lose track of every secret it names.
    fn read_index(&self) -> Result<BTreeMap<String, Location>, SecretError> {
        let unreadable =
            |err: String| SecretError::Unreadable(format!("{}: {err}", self.index_path.display()));
        match std::fs::read_to_string(&self.index_path) {
            Ok(text) => serde_json::from_str(&text).map_err(|err| unreadable(err.to_string())),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
            Err(err) => Err(unreadable(err.to_string())),
        }
    }

    fn write_index(&self, index: &BTreeMap<String, Location>) -> Result<(), SecretError> {
        let text =
            serde_json::to_string_pretty(index).map_err(|err| SecretError::Io(err.to_string()))?;
        crate::fs_atomic::write_private(&self.index_path, text.as_bytes())
            .map_err(|err| SecretError::Io(err.to_string()))
    }

    fn note_native_error(&self, error: Option<String>) {
        if let Ok(mut slot) = self.last_native_error.lock() {
            *slot = error;
        }
    }

    /// Read the secret for `account`.
    ///
    /// # Errors
    /// The account name is invalid or the holding backend failed.
    pub fn get(&self, account: &str) -> Result<Option<String>, SecretError> {
        validate(account, None)?;
        // Reading changes nothing, so an unreadable index still finds the secret.
        let index = self.read_index().unwrap_or_default();
        match index.get(account) {
            Some(Location::File) => self.file.get(account),
            Some(Location::Native) => match &self.native {
                Some(native) => native.get(account),
                None => Err(SecretError::Tool(
                    "the OS credential store is not available".into(),
                )),
            },
            None => {
                if let Some(native) = &self.native
                    && let Ok(Some(value)) = native.get(account)
                {
                    return Ok(Some(value));
                }
                self.file.get(account)
            }
        }
    }

    /// Store `secret` under `account`: native when possible, else the `0600` file. Returns where it went.
    ///
    /// # Errors
    /// The name or value is invalid, or both backends failed.
    pub fn put(&self, account: &str, secret: &str) -> Result<Location, SecretError> {
        validate(account, Some(secret))?;
        let mut index = self.read_index()?;
        let mut location = Location::File;
        if let Some(native) = &self.native {
            match native.put(account, secret) {
                Ok(()) => {
                    self.note_native_error(None);
                    location = Location::Native;
                }
                Err(err) => self.note_native_error(Some(err.to_string())),
            }
        }
        if location == Location::File {
            self.file.put(account, secret)?;
        } else if index.get(account) == Some(&Location::File) {
            self.file.delete(account)?;
        }
        index.insert(account.to_owned(), location);
        self.write_index(&index)?;
        Ok(location)
    }

    /// Remove `account` from every backend and the index.
    ///
    /// # Errors
    /// A backend or the index could not be updated.
    pub fn delete(&self, account: &str) -> Result<(), SecretError> {
        validate(account, None)?;
        let mut index = self.read_index()?;
        if let Some(native) = &self.native {
            native.delete(account)?;
        }
        self.file.delete(account)?;
        if index.remove(account).is_some() {
            self.write_index(&index)?;
        }
        Ok(())
    }

    /// Accounts starting with `prefix`, sorted, with their location (names only).
    #[must_use]
    pub fn list(&self, prefix: &str) -> Vec<EntryInfo> {
        self.read_index()
            .unwrap_or_default()
            .into_iter()
            .filter(|(account, _)| account.starts_with(prefix))
            .map(|(account, location)| EntryInfo { account, location })
            .collect()
    }

    /// Storage status for the Privacy pane. Does not touch the credential store.
    #[must_use]
    pub fn status(&self) -> StoreStatus {
        StoreStatus {
            native: self.native.as_ref().map(|backend| backend.name()),
            file_path: self.file.path().to_path_buf(),
            file_owner_only: !self.file.path().exists() || owner_only(self.file.path()),
            entries: self.list(""),
            // An unreadable index is what the user has to hear about first.
            last_native_error: self
                .read_index()
                .err()
                .map(|err| err.to_string())
                .or_else(|| {
                    self.last_native_error
                        .lock()
                        .ok()
                        .and_then(|slot| slot.clone())
                }),
        }
    }
}

/// `true` when only the owner can read `path` (always `true` where the platform has no modes).
#[must_use]
pub fn owner_only(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).is_ok_and(|meta| meta.permissions().mode() & 0o077 == 0)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        true
    }
}

/// True inside a cargo test binary, whose file name ends in `-<16 hex digits>` in every target
/// layout: tests must never read or write the developer's credential store.
/// `LUMEN_SECRET_BACKEND=native` opts back in.
fn under_test_harness() -> bool {
    std::env::current_exe().is_ok_and(|exe| {
        exe.file_stem()
            .and_then(|name| name.to_str())
            .and_then(|name| name.rsplit_once('-'))
            .is_some_and(|(_, hash)| {
                hash.len() == 16 && hash.bytes().all(|byte| byte.is_ascii_hexdigit())
            })
    })
}

fn native_backend() -> Option<Box<dyn SecretBackend>> {
    #[cfg(target_os = "macos")]
    {
        Some(Box::new(KeychainBackend::new(
            Box::new(SystemRunner),
            SERVICE,
            "/usr/bin/security",
        )))
    }
    #[cfg(target_os = "windows")]
    {
        Some(Box::new(WindowsCredBackend::new(
            Box::new(SystemRunner),
            SERVICE,
        )))
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        Some(Box::new(SecretToolBackend::new(
            Box::new(SystemRunner),
            SERVICE,
        )))
    }
}

/// A backend is usable when a lookup of a name that cannot exist answers without a tool error.
fn probe(backend: &dyn SecretBackend) -> bool {
    backend.get("lumen.probe.none").is_ok()
}

static GLOBAL: OnceLock<Arc<SecretStore>> = OnceLock::new();

/// The process-wide store for `data_dir` (opened on first use; later calls ignore `data_dir`).
pub fn global(data_dir: &Path) -> Arc<SecretStore> {
    Arc::clone(GLOBAL.get_or_init(|| Arc::new(SecretStore::open(data_dir))))
}

/// Resolve a config value: `secret:<account>` becomes the stored value (or `None` when it is
/// missing); any other text is returned unchanged.
#[must_use]
pub fn resolve_reference(store: &SecretStore, value: &str) -> Option<String> {
    match value.trim().strip_prefix(REFERENCE_PREFIX) {
        Some(account) => store.get(account.trim()).ok().flatten(),
        None => Some(value.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc as StdArc;

    use super::native::fakes::FakeTools;
    use super::*;

    fn dir(name: &str) -> crate::testutil::TestDir {
        crate::testutil::TestDir::with_prefix("lumen-store", name)
    }

    fn native(tools: &StdArc<FakeTools>) -> Box<dyn SecretBackend> {
        Box::new(SecretToolBackend::new(
            Box::new(StdArc::clone(tools)),
            SERVICE,
        ))
    }

    #[test]
    fn a_damaged_index_is_reported_and_never_written_over() {
        let dir = dir("damaged");
        let store = SecretStore::file_only(&dir);
        let index = dir.join(INDEX_FILE);
        std::fs::write(&index, b"{ not json \xff").unwrap();
        for refused in [
            store.put("github.a", "tok").map(drop),
            store.delete("github.a"),
        ] {
            assert!(
                matches!(refused, Err(SecretError::Unreadable(_))),
                "{refused:?}"
            );
        }
        assert_eq!(std::fs::read(&index).unwrap(), b"{ not json \xff");
        let shown = store.status().last_native_error.unwrap_or_default();
        assert!(shown.contains(INDEX_FILE), "{shown}");
    }

    #[test]
    fn account_names_are_restricted() {
        assert!(valid_account("github.main"));
        assert!(valid_account("provider:default:0"));
        assert!(!valid_account(""));
        assert!(!valid_account("has space"));
        assert!(!valid_account("quote\""));
        assert!(!valid_account(&"a".repeat(129)));
    }

    #[test]
    fn native_is_preferred_and_the_file_stays_empty() {
        let dir = dir("pref");
        let tools = StdArc::new(FakeTools::default());
        let store = SecretStore::with_backends(Some(native(&tools)), &dir);
        assert_eq!(store.put("github.a", "tok").unwrap(), Location::Native);
        assert_eq!(store.get("github.a").unwrap().as_deref(), Some("tok"));
        assert!(!dir.join("secrets.json").exists());
        let status = store.status();
        assert_eq!(status.native_count(), 1);
        assert_eq!(status.file_count(), 0);
        assert_eq!(status.native, Some("Secret Service (libsecret)"));
        let index = std::fs::read_to_string(dir.join("secrets-index.json")).unwrap();
        assert!(
            !index.contains("tok\""),
            "index must hold names only: {index}"
        );
        store.delete("github.a").unwrap();
        assert_eq!(store.get("github.a").unwrap(), None);
        assert!(store.list("").is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[derive(Debug)]
    struct Broken;
    impl SecretBackend for Broken {
        fn name(&self) -> &'static str {
            "broken"
        }
        fn get(&self, _: &str) -> Result<Option<String>, SecretError> {
            Err(SecretError::Tool("locked".into()))
        }
        fn put(&self, _: &str, _: &str) -> Result<(), SecretError> {
            Err(SecretError::Tool("locked".into()))
        }
        fn delete(&self, _: &str) -> Result<(), SecretError> {
            Ok(())
        }
    }

    #[test]
    fn a_failing_native_store_falls_back_to_the_file_and_says_so() {
        let dir = dir("fallback");
        let store = SecretStore::with_backends(Some(Box::new(Broken)), &dir);
        assert_eq!(store.put("linear.a", "k").unwrap(), Location::File);
        assert_eq!(store.get("linear.a").unwrap().as_deref(), Some("k"));
        let status = store.status();
        assert_eq!(status.file_count(), 1);
        assert!(status.file_owner_only);
        assert!(status.last_native_error.unwrap().contains("locked"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn replacing_a_file_secret_natively_removes_the_file_copy() {
        let dir = dir("move");
        let file_only = SecretStore::file_only(&dir);
        file_only.put("a.b", "old").unwrap();
        let tools = StdArc::new(FakeTools::default());
        let store = SecretStore::with_backends(Some(native(&tools)), &dir);
        assert_eq!(store.put("a.b", "new").unwrap(), Location::Native);
        assert_eq!(
            FileBackend::new(dir.join("secrets.json"))
                .get("a.b")
                .unwrap(),
            None
        );
        assert_eq!(store.get("a.b").unwrap().as_deref(), Some("new"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn invalid_input_is_rejected_before_any_backend() {
        let dir = dir("invalid");
        let store = SecretStore::file_only(&dir);
        assert!(store.put("bad name", "x").is_err());
        assert!(store.put("ok", "").is_err());
        assert!(store.put("ok", "a\0b").is_err());
        assert!(store.get("bad name").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn references_resolve_and_plain_values_pass_through() {
        let dir = dir("ref");
        let store = SecretStore::file_only(&dir);
        store.put("provider:default:0", "sk-real").unwrap();
        assert_eq!(
            resolve_reference(&store, "secret:provider:default:0").as_deref(),
            Some("sk-real")
        );
        assert_eq!(resolve_reference(&store, "secret:nope"), None);
        assert_eq!(
            resolve_reference(&store, "sk-plain").as_deref(),
            Some("sk-plain")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod harness_tests;
