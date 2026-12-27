//! Append-only run history (`automations.runs.jsonl`) with tail reads and
//! size-bounded compaction.

use super::AutomationRun;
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
    let mut runs = collapse_outcomes(runs);
    if runs.len() > max {
        let drop_count = runs.len() - max;
        runs.drain(..drop_count);
    }
    runs
}

/// Later lines for the same run (same automation and start time) replace the earlier ones, so a
/// launch outcome recorded after the fact updates the row it belongs to without rewriting the log.
fn collapse_outcomes(runs: Vec<AutomationRun>) -> Vec<AutomationRun> {
    let mut out: Vec<AutomationRun> = Vec::with_capacity(runs.len());
    for run in runs {
        match out.iter_mut().rev().find(|seen| {
            seen.automation_id == run.automation_id && seen.started_unix == run.started_unix
        }) {
            Some(seen) => *seen = run,
            None => out.push(run),
        }
    }
    out
}

/// Record how a run's launch ended (`Dispatched`, `DispatchFailed`, `Completed`, ...). Appends a line
/// for the same automation and start time; [`history`] shows only the latest line per run.
///
/// # Errors
///
/// Returns the history write error.
pub fn record_outcome(
    data_dir: &Path,
    automation_id: &str,
    started_unix: u64,
    status: super::RunStatus,
    detail: &str,
) -> Result<AutomationRun, String> {
    let run = AutomationRun {
        automation_id: automation_id.to_owned(),
        started_unix,
        status,
        detail: detail.to_owned(),
    };
    append_run(data_dir, &run)?;
    Ok(run)
}

/// Drop every recorded run of `automation_id`: deleting an automation deletes its history.
pub(super) fn forget_history(data_dir: &Path, automation_id: &str) -> Result<(), WorkspaceError> {
    let path = data_dir.join(RUNS_FILE);
    let Some(bytes) = read_tail(&path, MAX_RUNS_FILE_BYTES) else {
        return Ok(());
    };
    let mut kept = Vec::with_capacity(bytes.len());
    for line in bytes.split_inclusive(|byte| *byte == b'\n') {
        let owned = serde_json::from_slice::<AutomationRun>(line.trim_ascii())
            .is_ok_and(|run| run.automation_id == automation_id);
        if !owned {
            kept.extend_from_slice(line);
        }
    }
    Ok(lumen_core::fsutil::write_atomic(&path, kept)
        .map_err(|err| format!("failed to rewrite {}: {err}", path.display()))?)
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
