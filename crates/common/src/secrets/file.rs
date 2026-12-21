//! File backend: a JSON map in a `0600` file inside Lumen's data directory.
//!
//! This is the fallback when no OS credential store is usable. The values are **not encrypted**:
//! protection is the owner-only file mode plus the user's disk encryption. The Privacy pane says so.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::{SecretBackend, SecretError};

/// Largest secrets file read, in bytes.
const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;

/// Secrets in an owner-only JSON file.
#[derive(Clone, Debug)]
pub struct FileBackend {
    path: PathBuf,
}

impl FileBackend {
    /// Backend storing into `path` (created on first write).
    #[must_use]
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    /// Location of the file.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    fn load(&self) -> Result<BTreeMap<String, String>, SecretError> {
        let meta = match std::fs::metadata(&self.path) {
            Ok(meta) => meta,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
            Err(err) => return Err(SecretError::Io(err.to_string())),
        };
        if meta.len() > MAX_FILE_BYTES {
            return Err(SecretError::Unreadable("secrets file is too large".into()));
        }
        let text = std::fs::read_to_string(&self.path)
            .map_err(|err| SecretError::Unreadable(err.to_string()))?;
        if text.trim().is_empty() {
            return Ok(BTreeMap::new());
        }
        serde_json::from_str(&text).map_err(|err| SecretError::Unreadable(err.to_string()))
    }

    fn save(&self, map: &BTreeMap<String, String>) -> Result<(), SecretError> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent).map_err(|err| SecretError::Io(err.to_string()))?;
        }
        let text =
            serde_json::to_string_pretty(map).map_err(|err| SecretError::Io(err.to_string()))?;
        write_private(&self.path, text.as_bytes()).map_err(|err| SecretError::Io(err.to_string()))
    }
}

/// Atomically write `bytes` to `path` with mode `0600` (temp file in the same directory, then rename).
pub(super) fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let tmp = path.with_extension("tmp");
    {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&tmp)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        }
        file.write_all(bytes)?;
        file.sync_all()?;
    }
    std::fs::rename(&tmp, path)
}

impl SecretBackend for FileBackend {
    fn name(&self) -> &'static str {
        "file"
    }

    fn get(&self, account: &str) -> Result<Option<String>, SecretError> {
        Ok(self.load()?.remove(account))
    }

    fn put(&self, account: &str, secret: &str) -> Result<(), SecretError> {
        let mut map = self.load()?;
        map.insert(account.to_owned(), secret.to_owned());
        self.save(&map)
    }

    fn delete(&self, account: &str) -> Result<(), SecretError> {
        let mut map = self.load()?;
        if map.remove(account).is_some() {
            self.save(&map)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lumen-secrets-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn put_get_delete_round_trip_with_owner_only_mode() {
        let dir = dir("file");
        let backend = FileBackend::new(dir.join("secrets.json"));
        assert_eq!(backend.get("a").unwrap(), None);
        backend.put("a", "one").unwrap();
        backend.put("b", "two").unwrap();
        assert_eq!(backend.get("a").unwrap().as_deref(), Some("one"));
        backend.delete("a").unwrap();
        assert_eq!(backend.get("a").unwrap(), None);
        assert_eq!(backend.get("b").unwrap().as_deref(), Some("two"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(backend.path())
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_corrupt_file_is_reported_not_overwritten() {
        let dir = dir("corrupt");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("secrets.json");
        std::fs::write(&path, "{not json").unwrap();
        let backend = FileBackend::new(path.clone());
        assert!(matches!(backend.get("a"), Err(SecretError::Unreadable(_))));
        assert!(backend.put("a", "x").is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{not json");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
