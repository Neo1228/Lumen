//! The evidence ledger of a run: one line per judged acceptance criterion, in
//! `<data dir>/evidence/orchestration-<run>.jsonl`, in the same form as a chat's ledger so the
//! app shows both alike. The engine writes it itself, so runs driven from the command line are
//! recorded too. Lines are redacted first and the file is readable only by the user. Turning the
//! ledger off in Settings stops it.

use std::io::Write;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::model::{Criterion, CriterionResult, truncate};

/// Largest one run's ledger grows.
const MAX_BYTES: u64 = 8 * 1024 * 1024;
const TEXT_CHARS: usize = 2_000;

/// The ledger name of a run, as the Evidence page opens it.
#[must_use]
pub fn session_of(run_id: &str) -> String {
    format!("orchestration-{run_id}")
}

/// Where the ledger of a run is stored.
#[must_use]
pub fn path(data_dir: &Path, run_id: &str) -> PathBuf {
    let safe: String = session_of(run_id)
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_') {
                ch
            } else {
                '_'
            }
        })
        .collect();
    data_dir.join("evidence").join(format!("{safe}.jsonl"))
}

fn switched_off(data_dir: &Path) -> bool {
    std::fs::read_to_string(data_dir.join("pane_prefs.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|prefs| prefs.get("evidence_ledger").and_then(Value::as_bool))
        == Some(false)
}

fn clean(text: &str) -> String {
    let home = lumen_common::host::home_dir();
    truncate(
        &lumen_share::redact_text(text, home.as_deref()).0,
        TEXT_CHARS,
    )
}

/// One judged criterion, with the command line that checked it (empty for an approval).
pub(crate) struct Judged<'a> {
    pub(crate) criterion: &'a Criterion,
    pub(crate) result: &'a CriterionResult,
}

/// Append the judgements of `task`. A ledger that cannot be written never changes a gate.
pub(crate) fn record(data_dir: &Path, run_id: &str, task: &str, judged: &[Judged<'_>]) {
    if judged.is_empty() || switched_off(data_dir) {
        return;
    }
    let mut lines = String::new();
    for entry in judged {
        let command = crate::check::command_line(&entry.criterion.check);
        // What a command printed about a credential file is not kept: redaction only knows
        // the shapes of some keys.
        let secret = entry
            .criterion
            .check
            .iter()
            .any(|word| lumen_common::secret_paths::is_secret_path(Path::new(word)));
        let line = json!({
            "ts": entry.result.at,
            "kind": "criterion",
            "run": run_id,
            "task": task,
            "number": entry.result.number,
            "text": clean(&entry.criterion.text),
            "command": clean(&command),
            "passed": entry.result.passed,
            "by": entry.result.by.label(),
            "output": if secret { "[hidden]".to_owned() } else { clean(&entry.result.detail) },
        });
        lines.push_str(&line.to_string());
        lines.push('\n');
    }
    let _ = append(&path(data_dir, run_id), &lines);
}

fn append(path: &Path, lines: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    match std::fs::metadata(path) {
        Ok(meta) if meta.len() >= MAX_BYTES => Ok(()),
        Ok(_) => std::fs::OpenOptions::new()
            .append(true)
            .open(path)?
            .write_all(lines.as_bytes()),
        Err(_) => lumen_core::fsutil::write_private(path, lines.as_bytes()),
    }
}
