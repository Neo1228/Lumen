//! The desktop-written state snapshot (`companion-state.json`) served to paired phones.

use std::path::Path;

use super::MAX_STATE_BYTES;
use super::fsio::read_capped;

const STATE_FILE: &str = lumen_core::paths::COMPANION_STATE_FILE;

/// The snapshot re-serialised as compact JSON, or `None` when it is missing, oversized or not
/// valid JSON (callers fall back to a default state).
pub(crate) fn state_body(data_dir: &Path) -> Option<Vec<u8>> {
    let bytes = read_capped(&data_dir.join(STATE_FILE), MAX_STATE_BYTES)?;
    let value: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    serde_json::to_vec(&value).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> Result<crate::test_dir::TestDir, String> {
        crate::test_dir::TestDir::new(&format!("snapshot-{tag}"))
    }

    #[test]
    fn valid_snapshot_is_compacted_and_invalid_is_none() -> Result<(), String> {
        let dir = scratch("body")?;
        assert_eq!(state_body(&dir), None, "missing file");
        std::fs::write(dir.join(STATE_FILE), "{ \"b\": 1,\n \"a\": [ ] }")
            .map_err(|e| e.to_string())?;
        assert_eq!(
            state_body(&dir).as_deref(),
            Some(br#"{"a":[],"b":1}"#.as_slice())
        );
        std::fs::write(dir.join(STATE_FILE), "not json").map_err(|e| e.to_string())?;
        assert_eq!(state_body(&dir), None);
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn oversized_snapshot_is_ignored() -> Result<(), String> {
        let dir = scratch("big")?;
        let big = format!("[{}0]", "0,".repeat(MAX_STATE_BYTES as usize / 2));
        std::fs::write(dir.join(STATE_FILE), big).map_err(|e| e.to_string())?;
        assert_eq!(state_body(&dir), None);
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
}
