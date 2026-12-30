//! The Settings switch of the evidence ledger, for every crate that writes to it.

use std::path::Path;

use serde_json::Value;

/// The user turned the evidence ledger off in Settings.
#[must_use]
pub fn ledger_off(data_dir: &Path) -> bool {
    // lossy-read: another file is what gets written.
    std::fs::read_to_string(data_dir.join("pane_prefs.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|prefs| prefs.get("evidence_ledger").and_then(Value::as_bool))
        == Some(false)
}
