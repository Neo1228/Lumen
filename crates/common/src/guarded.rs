//! Files that decide what an agent may do (the approval ledger, trust and gate records). Lumen
//! counts its own writes here, so a change it did not make during a tool call can be told apart
//! from one it did.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, PoisonError};

static WRITES: LazyLock<Mutex<HashMap<PathBuf, u64>>> = LazyLock::new(Mutex::default);

/// One spelling per file, whether or not it exists yet.
fn key(path: &Path) -> PathBuf {
    match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) => crate::paths::canonicalize(parent)
            .unwrap_or_else(|_| parent.to_path_buf())
            .join(name),
        _ => path.to_path_buf(),
    }
}

/// Record that Lumen is about to replace `path`.
pub fn wrote(path: &Path) {
    let mut writes = WRITES.lock().unwrap_or_else(PoisonError::into_inner);
    *writes.entry(key(path)).or_default() += 1;
}

/// How many times Lumen replaced `path` in this process.
#[must_use]
pub fn generation(path: &Path) -> u64 {
    let writes = WRITES.lock().unwrap_or_else(PoisonError::into_inner);
    writes.get(&key(path)).copied().unwrap_or_default()
}
