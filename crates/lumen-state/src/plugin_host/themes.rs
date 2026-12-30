//! Theme files a plugin contributes.

use super::*;

/// Mirror the themes of active plugins into `<data>/themes/plugin-<plugin>-<theme>.json`, where the
/// existing theme loader finds them, and remove mirrors of plugins that went away.
pub(super) fn sync_theme_files(data_dir: &std::path::Path, plugins: &[Plugin]) {
    let dir = data_dir.join("themes");
    let mut wanted: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for entry in registry::entries(plugins, |c| c.themes.as_slice())
        .into_iter()
        .chain(registry::entries(plugins, |c| c.terminal_themes.as_slice()))
    {
        let Ok(bytes) = std::fs::read(entry.plugin.path(&entry.item.path)) else {
            continue;
        };
        if bytes.len() as u64 > lumen_workspace::plugins::v2::devtools::MAX_THEME_BYTES {
            continue;
        }
        wanted.insert(
            format!("plugin-{}-{}.json", entry.plugin.id(), entry.item.id),
            bytes,
        );
    }
    if wanted.is_empty() && !dir.is_dir() {
        return;
    }
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(existing) = std::fs::read_dir(&dir) {
        for file in existing.filter_map(Result::ok) {
            let name = file.file_name().to_string_lossy().into_owned();
            if name.starts_with("plugin-") && name.ends_with(".json") && !wanted.contains_key(&name)
            {
                let _ = std::fs::remove_file(file.path());
            }
        }
    }
    for (name, bytes) in wanted {
        let path = dir.join(&name);
        if std::fs::read(&path).ok().as_deref() != Some(bytes.as_slice()) {
            let _ = lumen_core::fsutil::write_atomic(&path, bytes);
        }
    }
}
