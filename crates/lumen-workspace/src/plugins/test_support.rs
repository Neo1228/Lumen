//! Shared fixtures for the plugin module tests.

use lumen_common::testutil::TestDir;
use std::fs;
use std::path::Path;

pub(super) fn test_dir(label: &str) -> TestDir {
    TestDir::new(label)
}

pub(super) fn write_manifest(base_plugins_dir: &Path, id: &str, manifest: &str) {
    let dir = base_plugins_dir.join(id);
    assert!(fs::create_dir_all(&dir).is_ok(), "create plugin dir");
    assert!(
        fs::write(dir.join("lumen-plugin.json"), manifest).is_ok(),
        "write manifest"
    );
}

/// Trust the discovered plugin `id` at its current manifest hash.
pub(super) fn trust_current(cwd: &Path, data: &Path, id: &str) -> bool {
    super::discover(cwd, data)
        .iter()
        .find(|plugin| plugin.id == id)
        .is_some_and(|plugin| {
            super::set_trusted(data, &plugin.key(), true, &plugin.manifest_hash).is_ok()
        })
}
