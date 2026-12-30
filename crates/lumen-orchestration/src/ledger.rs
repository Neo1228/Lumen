//! The evidence ledger of a run: one line per judged acceptance criterion, in
//! `<data dir>/evidence/orchestration-<run>.jsonl`, in the same form as a chat's ledger so the
//! app shows both alike. The engine writes it itself, so runs driven from the command line are
//! recorded too. Lines are redacted first and the file is readable only by the user. Turning the
//! ledger off in Settings stops it.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Value, json};

use crate::model::{Criterion, CriterionResult, truncate};
use crate::provider::ProviderHost;

/// Largest one run's ledger grows.
const MAX_BYTES: u64 = 8 * 1024 * 1024;
const TEXT_CHARS: usize = 2_000;
const LOCK_TIMEOUT: Duration = Duration::from_secs(5);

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
    // lossy-read: another file is what gets written.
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

/// Append the judgements of `task`, through the host's recorder when there is one. A ledger
/// that cannot be written never changes a gate.
pub(crate) fn record(
    data_dir: &Path,
    run_id: &str,
    task: &str,
    judged: &[Judged<'_>],
    host: Option<&dyn ProviderHost>,
) {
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
    let path = path(data_dir, run_id);
    let _ = match host {
        Some(host) => host.append_ledger(&path, &lines),
        None => append(&path, &lines),
    };
}

/// The lock every writer of the ledger at `path` holds while it appends or trims, in a folder
/// of its own so that nothing listing the ledgers sees it. The recorder of provider turns
/// (`lumen_provider::record`), which trims a full ledger, uses the same file.
#[must_use]
pub fn lock_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".lock");
    path.with_file_name(".locks").join(name)
}

fn append(path: &Path, lines: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // Held until the end of the write: a trim moves the ledger aside, and an append to the
    // file it replaced would be lost.
    let _lock = lumen_common::fslock::lock_file(&lock_path(path), LOCK_TIMEOUT)?;
    match std::fs::metadata(path) {
        Ok(meta) if meta.len() >= MAX_BYTES => Ok(()),
        Ok(_) => {
            let mut file = std::fs::OpenOptions::new()
                .read(true)
                .append(true)
                .open(path)?;
            // A crash can leave half a line; the next record must not be glued to it.
            if crate::store::ends_mid_line(&mut file) {
                file.write_all(b"\n")?;
            }
            file.write_all(lines.as_bytes())
        }
        Err(_) => lumen_core::fsutil::write_private(path, lines.as_bytes()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_torn_last_line_does_not_swallow_the_next_record() {
        let dir = lumen_common::testutil::TestDir::new("ledger-torn");
        let path = dir.join("evidence").join("orchestration-r.jsonl");
        append(&path, "first\n").unwrap_or_else(|err| panic!("{err}"));
        std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .and_then(|mut file| file.write_all(b"{\"to"))
            .unwrap_or_else(|err| panic!("{err}"));
        append(&path, "second\n").unwrap_or_else(|err| panic!("{err}"));
        assert_eq!(
            std::fs::read_to_string(&path).ok().as_deref(),
            Some("first\n{\"to\nsecond\n")
        );
    }

    #[test]
    fn an_append_waits_for_whoever_holds_the_ledger() {
        let dir = lumen_common::testutil::TestDir::new("ledger-lock");
        let path = dir.join("evidence").join("orchestration-r.jsonl");
        append(&path, "first\n").unwrap_or_else(|err| panic!("{err}"));
        let held = lumen_common::fslock::lock_file(&lock_path(&path), LOCK_TIMEOUT)
            .unwrap_or_else(|err| panic!("{err}"));
        let writer = {
            let path = path.clone();
            std::thread::spawn(move || append(&path, "second\n"))
        };
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(
            std::fs::read_to_string(&path).ok().as_deref(),
            Some("first\n")
        );
        drop(held);
        assert!(writer.join().is_ok_and(|written| written.is_ok()));
        assert_eq!(
            std::fs::read_to_string(&path).ok().as_deref(),
            Some("first\nsecond\n")
        );
    }
}
