//! Append-only audit log of capability decisions: `<data>/plugins/audit.log.jsonl` (owner-only),
//! rotated to `.1` at 1 MiB. Entries name the method, the capability and a short, secret-free
//! detail (a relative path, a host, a program, a key name); parameter values are never logged.

use serde_json::{Value, json};
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

const FILE: &str = "audit.log.jsonl";
const MAX_BYTES: u64 = 1024 * 1024;
const MAX_DETAIL_CHARS: usize = 200;
static WRITE: Mutex<()> = Mutex::new(());

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Allowed,
    Denied,
    Error,
}

impl Outcome {
    pub fn name(self) -> &'static str {
        match self {
            Self::Allowed => "allowed",
            Self::Denied => "denied",
            Self::Error => "error",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuditEntry {
    pub ts: u64,
    pub plugin: String,
    pub method: String,
    pub capability: Option<String>,
    pub outcome: String,
    pub detail: String,
}

#[derive(Clone, Debug)]
pub struct Audit {
    path: PathBuf,
    max_bytes: u64,
}

impl Audit {
    /// The log under `<plugins dir>/audit.log.jsonl`.
    pub fn new(plugins_dir: &Path) -> Self {
        Self {
            path: plugins_dir.join(FILE),
            max_bytes: MAX_BYTES,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Append one decision. Failures to write never fail the call being audited.
    pub fn record(
        &self,
        plugin: &str,
        method: &str,
        capability: Option<&str>,
        outcome: Outcome,
        detail: &str,
    ) {
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let detail: String = detail
            .chars()
            .map(|ch| if ch.is_control() { ' ' } else { ch })
            .take(MAX_DETAIL_CHARS)
            .collect();
        let line = json!({"ts": ts, "plugin": plugin, "method": method, "capability": capability, "outcome": outcome.name(), "detail": detail});
        let _guard = WRITE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(parent) = self.path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if fs::metadata(&self.path).is_ok_and(|meta| meta.len() > self.max_bytes) {
            let _ = fs::rename(&self.path, self.path.with_extension("jsonl.1"));
        }
        let mut options = fs::OpenOptions::new();
        options.create(true).append(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            options.mode(0o600);
        }
        if let Ok(mut file) = options.open(&self.path) {
            let _ = writeln!(file, "{line}");
        }
    }

    /// The newest `limit` entries (oldest first), optionally for one plugin.
    pub fn tail(&self, plugin: Option<&str>, limit: usize) -> Vec<AuditEntry> {
        let Ok(text) = fs::read_to_string(&self.path) else {
            return Vec::new();
        };
        let mut entries: Vec<AuditEntry> = text
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .filter_map(|value| {
                Some(AuditEntry {
                    ts: value.get("ts")?.as_u64()?,
                    plugin: value.get("plugin")?.as_str()?.to_owned(),
                    method: value.get("method")?.as_str()?.to_owned(),
                    capability: value
                        .get("capability")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                    outcome: value.get("outcome")?.as_str()?.to_owned(),
                    detail: value.get("detail")?.as_str()?.to_owned(),
                })
            })
            .filter(|entry| plugin.is_none_or(|id| entry.plugin == id))
            .collect();
        let skip = entries.len().saturating_sub(limit);
        entries.drain(..skip);
        entries
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_common::testutil::TestDir;

    #[test]
    fn records_filters_and_sanitises() {
        let dir = TestDir::new("audit");
        let audit = Audit::new(&dir);
        audit.record(
            "a",
            "fs.read",
            Some("fs:read"),
            Outcome::Allowed,
            "src/lib.rs",
        );
        audit.record(
            "b",
            "net.fetch",
            Some("net:fetch"),
            Outcome::Denied,
            "evil.dev\nforged line",
        );
        audit.record(
            "a",
            "storage.get",
            Some("storage:own"),
            Outcome::Error,
            &"x".repeat(500),
        );
        let all = audit.tail(None, 10);
        assert_eq!(all.len(), 3);
        assert_eq!(all[1].detail, "evil.dev forged line");
        assert_eq!(all[2].detail.chars().count(), MAX_DETAIL_CHARS);
        let only_a = audit.tail(Some("a"), 10);
        assert_eq!(
            only_a.iter().map(|e| e.method.as_str()).collect::<Vec<_>>(),
            ["fs.read", "storage.get"]
        );
        assert_eq!(audit.tail(None, 1).len(), 1);
        assert_eq!(audit.tail(None, 1)[0].plugin, "a");
    }

    #[cfg(unix)]
    #[test]
    fn log_is_owner_only_and_rotates() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = TestDir::new("audit-rotate");
        let audit = Audit::new(&dir);
        audit.record("a", "m", None, Outcome::Allowed, "");
        let mode = fs::metadata(audit.path()).map(|m| m.permissions().mode() & 0o777);
        assert_eq!(mode.ok(), Some(0o600));
        let mut audit = audit;
        audit.max_bytes = 2048;
        let big = "y".repeat(MAX_DETAIL_CHARS);
        for _ in 0..20 {
            audit.record("a", "m", None, Outcome::Allowed, &big);
        }
        assert!(dir.join("audit.log.jsonl.1").exists());
    }
}
