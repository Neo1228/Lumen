//! Append-only run history (`automations.runs.jsonl`) with tail reads and
//! size-bounded compaction.

use super::AutomationRun;
#[cfg(test)]
use super::RunStatus;
use crate::error::WorkspaceError;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

const RUNS_FILE: &str = "automations.runs.jsonl";
const MAX_HISTORY_READ_BYTES: u64 = 512 * 1024;
const MAX_RUNS_FILE_BYTES: u64 = 2 * MAX_HISTORY_READ_BYTES;

/// Read the tail of `$data_dir/automations.runs.jsonl`, newest last.
pub fn history(data_dir: &Path, max: usize) -> Vec<AutomationRun> {
    if max == 0 {
        return Vec::new();
    }
    let path = data_dir.join(RUNS_FILE);
    let Some(bytes) = read_tail(&path, MAX_HISTORY_READ_BYTES) else {
        return Vec::new();
    };
    let mut runs = Vec::new();
    for raw in bytes.split(|byte| *byte == b'\n') {
        let Ok(line) = std::str::from_utf8(raw) else {
            continue;
        };
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Ok(run) = serde_json::from_str::<AutomationRun>(line) {
            runs.push(run);
        }
    }
    if runs.len() > max {
        let drop_count = runs.len() - max;
        runs.drain(..drop_count);
    }
    runs
}

fn read_tail(path: &Path, max_bytes: u64) -> Option<Vec<u8>> {
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    if len > max_bytes {
        file.seek(SeekFrom::Start(len - max_bytes)).ok()?;
    }
    let mut bytes = Vec::new();
    file.take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)
        .ok()?;
    if len > max_bytes || bytes.len() as u64 > max_bytes {
        bytes.truncate(max_bytes as usize);
        match bytes.iter().position(|byte| *byte == b'\n') {
            Some(index) => {
                bytes.drain(..=index);
            }
            None => bytes.clear(),
        }
    }
    Some(bytes)
}

pub(super) fn append_run(data_dir: &Path, run: &AutomationRun) -> Result<(), WorkspaceError> {
    fs::create_dir_all(data_dir)
        .map_err(|err| format!("failed to create {}: {err}", data_dir.display()))?;
    let path = data_dir.join(RUNS_FILE);
    let mut line = serde_json::to_string(run)
        .map_err(|err| format!("failed to serialize automation run: {err}"))?;
    line.push('\n');
    let needs_newline = match File::open(&path) {
        Ok(mut existing) => {
            let len = existing.metadata().map(|meta| meta.len()).unwrap_or(0);
            if len == 0 {
                false
            } else {
                existing.seek(SeekFrom::End(-1)).is_ok() && {
                    let mut last = [0u8; 1];
                    existing.read_exact(&mut last).is_ok() && last[0] != b'\n'
                }
            }
        }
        Err(_) => false,
    };
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|err| format!("failed to open {}: {err}", path.display()))?;
    if needs_newline {
        file.write_all(b"\n")
            .map_err(|err| format!("failed to append {}: {err}", path.display()))?;
    }
    file.write_all(line.as_bytes())
        .map_err(|err| format!("failed to append {}: {err}", path.display()))?;
    let size = file.metadata().map(|meta| meta.len()).unwrap_or(0);
    drop(file);
    if size > MAX_RUNS_FILE_BYTES {
        compact_runs(&path)?;
    }
    Ok(())
}

fn compact_runs(path: &Path) -> Result<(), WorkspaceError> {
    let tail = read_tail(path, MAX_HISTORY_READ_BYTES).unwrap_or_default();
    Ok(lumen_core::fsutil::write_atomic(path, tail)
        .map_err(|err| format!("failed to compact {}: {err}", path.display()))?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::automations::test_support::temp_dir;

    fn run(started_unix: u64, detail: &str) -> AutomationRun {
        AutomationRun {
            automation_id: "a".to_string(),
            started_unix,
            status: RunStatus::Ready,
            detail: detail.to_string(),
        }
    }

    /// Lines as written before `status` became a typed enum (plain strings), plus a status from a newer build.
    const LEGACY_LOG: &str = concat!(
        r#"{"automation_id":"nightly","started_unix":1700000000,"status":"ready","detail":"workspace=/w prompt=go"}"#,
        "\n",
        r#"{"automation_id":"nightly","started_unix":1700000100,"status":"skipped_precheck","detail":"exit code 3"}"#,
        "\n",
        r#"{"automation_id":"nightly","started_unix":1700000200,"status":"cancelled_by_user","detail":""}"#,
        "\n",
    );

    #[test]
    fn legacy_string_statuses_load_and_round_trip_unchanged() {
        let dir = temp_dir("history-legacy");
        assert!(fs::write(dir.join(RUNS_FILE), LEGACY_LOG).is_ok());
        let runs = history(&dir, 10);
        let statuses: Vec<&RunStatus> = runs.iter().map(|run| &run.status).collect();
        assert_eq!(
            statuses,
            [
                &RunStatus::Ready,
                &RunStatus::SkippedPrecheck,
                &RunStatus::Other("cancelled_by_user".to_string())
            ]
        );
        let rewritten: Vec<String> = runs
            .iter()
            .filter_map(|run| serde_json::to_string(run).ok())
            .collect();
        let original: Vec<&str> = LEGACY_LOG.lines().collect();
        assert_eq!(
            rewritten, original,
            "serialising must reproduce the legacy bytes"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn append_after_unterminated_line_starts_a_new_record() {
        let dir = temp_dir("history-newline");
        let path = dir.join(RUNS_FILE);
        assert!(fs::write(&path, "{\"torn\":").is_ok());
        assert!(append_run(&dir, &run(7, "x")).is_ok());
        let runs = history(&dir, 10);
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].started_unix, 7);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn oversized_log_is_compacted_to_a_line_aligned_tail() {
        let dir = temp_dir("history-compact");
        let detail = "d".repeat(1_000);
        let total = 1_200_u64;
        for n in 0..total {
            assert!(append_run(&dir, &run(n, &detail)).is_ok());
        }
        let size = fs::metadata(dir.join(RUNS_FILE))
            .map(|m| m.len())
            .unwrap_or(0);
        assert!(size <= MAX_RUNS_FILE_BYTES, "log not compacted: {size}");
        let runs = history(&dir, usize::MAX);
        assert_eq!(runs.last().map(|r| r.started_unix), Some(total - 1));
        // Every surviving line parses: compaction never leaves a torn record.
        let text = fs::read_to_string(dir.join(RUNS_FILE)).unwrap_or_default();
        assert!(
            text.lines()
                .all(|line| serde_json::from_str::<AutomationRun>(line).is_ok())
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
