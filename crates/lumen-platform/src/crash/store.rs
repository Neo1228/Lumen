//! The report store: `<data_dir>/crashes/reports.json`, at most [`MAX_REPORTS`] reports, written
//! atomically and owner-only, with a status per report and de-duplication of back-to-back
//! duplicates (a panic storm writes one report, not fifty).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::breadcrumbs::Crumb;
use super::redact;
use crate::error::Result;

/// Reports kept; older ones are dropped.
pub const MAX_REPORTS: usize = 10;
/// A report equal to the previous one within this many seconds is not stored again.
pub const DEDUPE_SECS: u64 = 5;
const MAX_FILE_BYTES: u64 = 512 * 1024;
const BACKTRACE_MAX: usize = 8 * 1024;
const MESSAGE_MAX: usize = 4000;

/// What happened to a report.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// Not yet shown to the user.
    #[default]
    Pending,
    /// Shown and dismissed; kept so the user can still copy or send it.
    Dismissed,
    /// Uploaded to the user's endpoint.
    Sent,
}

/// One crash.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Report {
    pub id: String,
    pub time: u64,
    pub version: String,
    pub os: String,
    pub arch: String,
    pub thread: String,
    pub message: String,
    pub location: String,
    pub backtrace: String,
    pub breadcrumbs: Vec<Crumb>,
    pub status: Status,
}

impl Report {
    /// A redacted report for a panic.
    #[must_use]
    pub fn new(
        message: &str,
        location: &str,
        thread: &str,
        backtrace: &str,
        breadcrumbs: Vec<Crumb>,
        time: u64,
    ) -> Self {
        let clip =
            |text: &str, max: usize| redact::redact(text).chars().take(max).collect::<String>();
        let message = clip(message.trim(), MESSAGE_MAX);
        let location = clip(location, 300);
        let id = format!(
            "{time:x}-{:08x}",
            lumen_core::hash::fnv1a64(format!("{message}{location}").as_bytes()) as u32
        );
        Self {
            id,
            time,
            version: env!("CARGO_PKG_VERSION").to_owned(),
            os: std::env::consts::OS.to_owned(),
            arch: std::env::consts::ARCH.to_owned(),
            thread: clip(thread, 64),
            message,
            location,
            backtrace: clip(backtrace, BACKTRACE_MAX),
            breadcrumbs,
            status: Status::Pending,
        }
    }

    /// The text the dialog previews and "Copy" puts on the clipboard: exactly what an upload sends.
    #[must_use]
    pub fn text(&self) -> String {
        let mut out = format!(
            "Lumen {} ({} {})\nthread: {}\nat: {}\n\n{}\n",
            self.version, self.os, self.arch, self.thread, self.location, self.message
        );
        if !self.breadcrumbs.is_empty() {
            out.push_str("\nbreadcrumbs:\n");
            for crumb in &self.breadcrumbs {
                out.push_str(&format!(
                    "  [{}] {}: {}\n",
                    crumb.time, crumb.category, crumb.message
                ));
            }
        }
        if !self.backtrace.is_empty() {
            out.push_str("\nbacktrace:\n");
            out.push_str(&self.backtrace);
            out.push('\n');
        }
        out
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct File {
    schema: u32,
    reports: Vec<Report>,
}

/// The store rooted at a data directory.
#[derive(Clone, Debug)]
pub struct Store {
    path: PathBuf,
}

impl Store {
    /// The store under `data_dir/crashes`.
    #[must_use]
    pub fn new(data_dir: &Path) -> Self {
        Self {
            path: data_dir.join("crashes").join("reports.json"),
        }
    }

    /// Directory holding the store (for "open folder").
    #[must_use]
    pub fn dir(&self) -> PathBuf {
        self.path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default()
    }

    fn read(&self) -> File {
        if std::fs::metadata(&self.path).is_ok_and(|meta| meta.len() > MAX_FILE_BYTES) {
            return File::default();
        }
        std::fs::read_to_string(&self.path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    fn write(&self, mut file: File) -> Result<()> {
        file.schema = 1;
        if let Some(dir) = self.path.parent() {
            lumen_core::fsutil::ensure_private_dir(dir)?;
        }
        lumen_core::fsutil::write_private(&self.path, serde_json::to_vec_pretty(&file)?)?;
        Ok(())
    }

    /// All reports, newest first.
    #[must_use]
    pub fn all(&self) -> Vec<Report> {
        let mut reports = self.read().reports;
        reports.sort_by_key(|report| std::cmp::Reverse(report.time));
        reports
    }

    /// Store a report; returns false when it duplicates the previous one.
    pub fn add(&self, report: Report) -> Result<bool> {
        let mut file = self.read();
        let duplicate = file.reports.last().is_some_and(|last| {
            last.message == report.message
                && last.location == report.location
                && report.time.saturating_sub(last.time) <= DEDUPE_SECS
        });
        if duplicate {
            return Ok(false);
        }
        file.reports.push(report);
        let excess = file.reports.len().saturating_sub(MAX_REPORTS);
        file.reports.drain(..excess);
        self.write(file)?;
        Ok(true)
    }

    /// The newest report that was never shown.
    #[must_use]
    pub fn latest_pending(&self) -> Option<Report> {
        self.all()
            .into_iter()
            .find(|report| report.status == Status::Pending)
    }

    /// Change a report's status.
    pub fn set_status(&self, id: &str, status: Status) -> Result<()> {
        let mut file = self.read();
        for report in &mut file.reports {
            if report.id == id {
                report.status = status;
            }
        }
        self.write(file)
    }

    /// Delete one report.
    pub fn delete(&self, id: &str) -> Result<()> {
        let mut file = self.read();
        file.reports.retain(|report| report.id != id);
        self.write(file)
    }

    /// Delete every report.
    pub fn clear(&self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(message: &str, time: u64) -> Report {
        Report::new(
            message,
            "src/x.rs:1:1",
            "main",
            "frame 0\nframe 1",
            vec![],
            time,
        )
    }

    #[test]
    fn reports_are_stored_newest_first_bounded_and_owner_only() {
        let data = lumen_core::testutil::temp_dir("crash-store");
        let store = Store::new(&data);
        for index in 0..15u64 {
            assert!(
                store
                    .add(report(&format!("boom {index}"), 100 + index * 60))
                    .expect("add")
            );
        }
        let all = store.all();
        assert_eq!(all.len(), MAX_REPORTS);
        assert_eq!(all[0].message, "boom 14");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(data.join("crashes/reports.json"))
                .expect("meta")
                .permissions()
                .mode();
            assert_eq!(mode & 0o077, 0);
        }
    }

    #[test]
    fn back_to_back_duplicates_are_dropped() {
        let data = lumen_core::testutil::temp_dir("crash-dedupe");
        let store = Store::new(&data);
        assert!(store.add(report("same", 100)).expect("add"));
        assert!(!store.add(report("same", 103)).expect("dup"));
        assert!(store.add(report("same", 200)).expect("later"));
        assert!(store.add(report("different", 201)).expect("other"));
        assert_eq!(store.all().len(), 3);
    }

    #[test]
    fn status_delete_and_pending_selection() {
        let data = lumen_core::testutil::temp_dir("crash-status");
        let store = Store::new(&data);
        store.add(report("a", 100)).expect("a");
        store.add(report("b", 200)).expect("b");
        let newest = store.latest_pending().expect("pending");
        assert_eq!(newest.message, "b");
        store
            .set_status(&newest.id, Status::Dismissed)
            .expect("status");
        assert_eq!(store.latest_pending().expect("next").message, "a");
        store.delete(&newest.id).expect("delete");
        assert_eq!(store.all().len(), 1);
        store.clear();
        assert!(store.all().is_empty());
    }

    #[test]
    fn secrets_never_reach_the_stored_text() {
        let data = lumen_core::testutil::temp_dir("crash-secret");
        let store = Store::new(&data);
        let report = Report::new(
            "failed with token=abcdefghijklmnopqrstuvwxyz and Bearer zzzz1234567890",
            "x",
            "t",
            "",
            vec![],
            5,
        );
        store.add(report).expect("add");
        let text = std::fs::read_to_string(data.join("crashes/reports.json")).expect("file");
        assert!(
            !text.contains("abcdefghijklmnopqrstuvwxyz") && !text.contains("zzzz1234567890"),
            "{text}"
        );
        let preview = store.all()[0].text();
        assert!(preview.contains("thread: t") && preview.contains("***"));
    }

    #[test]
    fn a_damaged_or_oversized_store_reads_as_empty() {
        let data = lumen_core::testutil::temp_dir("crash-damaged");
        let store = Store::new(&data);
        std::fs::create_dir_all(data.join("crashes")).expect("dir");
        std::fs::write(data.join("crashes/reports.json"), "{{{ not json").expect("write");
        assert!(store.all().is_empty());
        store.add(report("fresh", 1)).expect("add over damage");
        assert_eq!(store.all().len(), 1);
    }
}
