#![allow(dead_code)]
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
//! Shared test helpers: temporary home directories under the system temp folder and fixture paths.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use lumen_agent_history::Source;
use lumen_agent_history::{ScanLimits, SessionMeta, SourcePrefs};

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// Checked-in HOME fixture directory. Tests pass it directly and never read the real HOME.
#[allow(dead_code)]
pub fn fixture_home() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("homes")
        .join("fixture")
}

/// Golden output directory.
pub fn golden_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("golden")
}

/// A private temporary directory removed on drop.
pub struct TempDir(pub PathBuf);

impl TempDir {
    pub fn new(tag: &str) -> Self {
        let id = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!(
            "lumen-agent-history-{tag}-{}-{id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("temp dir can be created");
        Self(dir)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Every source enabled.
pub fn all_prefs() -> SourcePrefs {
    let mut prefs = SourcePrefs::default();
    for source in Source::ALL {
        prefs.set_enabled(source, true);
    }
    prefs.rate_limit_polling = true;
    prefs
}

/// Normalise a session row so golden files stay machine independent.
pub fn normalized_meta(meta: &SessionMeta, home: &Path) -> serde_json::Value {
    let relative = meta.path.strip_prefix(home).map_or_else(
        |_| {
            meta.path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
        },
        |path| Some(path.to_string_lossy().into_owned()),
    );
    serde_json::json!({
        "source": meta.source,
        "id": meta.id,
        "title": meta.title,
        "cwd": meta.cwd.as_ref().map(|path| path.to_string_lossy().into_owned()),
        "path": relative,
        "sqlite_key": meta.sqlite_key,
        "store": meta.store,
        "branch": meta.branch,
        "model": meta.model,
        "created": meta.created,
        "message_count": meta.message_count,
        "tokens": meta.tokens,
    })
}

/// Compare `actual` with a golden file; when `UPDATE_GOLDEN=1` is set the golden file is written.
pub fn assert_golden(name: &str, actual: &serde_json::Value) {
    let path = golden_dir().join(name);
    let body = serde_json::to_string_pretty(actual).expect("json serializes");
    if std::env::var("UPDATE_GOLDEN").ok().as_deref() == Some("1") {
        fs::create_dir_all(golden_dir()).expect("golden dir");
        fs::write(&path, body + "\n").expect("golden written");
        return;
    }
    let expected = fs::read_to_string(&path).expect("golden file exists");
    assert_eq!(
        expected.trim_end(),
        body.trim_end(),
        "golden mismatch: {name}"
    );
}

/// Write a fixture file under `root`, creating parents.
pub fn write_file(root: &Path, relative: &str, body: &[u8]) {
    let path = root.join(relative);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("parent dir");
    }
    fs::write(path, body).expect("fixture file");
}

/// Default limits shared by tests.
pub fn limits() -> ScanLimits {
    ScanLimits::default()
}
