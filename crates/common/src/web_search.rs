//! Whether the built-in agent may use a provider's own web search: off unless the user turned it
//! on. Stored in `web-search.json` in the data folder, which the provider reads for every turn.

use std::path::Path;

const FILE: &str = "web-search.json";

/// The stored choice. No file, or one that cannot be understood, is off.
#[must_use]
pub fn load(data_dir: &Path) -> bool {
    std::fs::read(data_dir.join(FILE))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .is_some_and(|value| value["enabled"] == true)
}

/// Store the choice for `data_dir`.
///
/// # Errors
///
/// The file cannot be written.
pub fn save(data_dir: &Path, enabled: bool) -> std::io::Result<()> {
    std::fs::create_dir_all(data_dir)?;
    let text = serde_json::json!({"enabled": enabled}).to_string();
    crate::fs_atomic::write_atomic(&data_dir.join(FILE), text)
}
