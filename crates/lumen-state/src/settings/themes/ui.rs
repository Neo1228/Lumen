//! The loaded themes and watching the themes folder.

use super::*;

/// A loaded theme and the file stem it lives under.
#[derive(Clone, Debug, PartialEq)]
pub struct LoadedTheme {
    pub id: String,
    pub theme: ThemeFile,
}

/// Directory-scanned theme cache with the signature of the last scan.
#[derive(Debug, Default)]
pub(crate) struct ThemesUi {
    pub(crate) loaded: Vec<LoadedTheme>,
    pub(super) signature: Option<u64>,
}

impl ThemesUi {
    pub(super) fn signature(dir: &Path) -> u64 {
        let mut entries: Vec<(String, u64, u128)> = Vec::new();
        if let Ok(read) = std::fs::read_dir(dir) {
            for entry in read.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if !name.ends_with(".json") {
                    continue;
                }
                let meta = entry.metadata().ok();
                let len = meta.as_ref().map_or(0, |m| m.len());
                let modified = meta
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_nanos());
                entries.push((name, len, modified));
            }
        }
        entries.sort();
        // FNV-1a over the directory listing.
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        for (name, len, modified) in entries {
            for byte in name.bytes() {
                hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
            }
            hash = (hash ^ len).wrapping_mul(0x0100_0000_01b3);
            hash = (hash ^ modified as u64).wrapping_mul(0x0100_0000_01b3);
        }
        hash
    }

    pub(super) fn read_dir(dir: &Path) -> Vec<LoadedTheme> {
        let mut loaded = Vec::new();
        let Ok(read) = std::fs::read_dir(dir) else {
            return loaded;
        };
        for entry in read.flatten() {
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
                continue;
            }
            let Some(id) = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .map(str::to_owned)
            else {
                continue;
            };
            let Ok(text) = crate::persist::read_capped_at(&path, MAX_THEME_BYTES) else {
                continue;
            };
            if let Ok(theme) = ThemeFile::parse(&text) {
                loaded.push(LoadedTheme { id, theme });
            }
        }
        loaded.sort_by(|a, b| {
            a.theme
                .name
                .to_lowercase()
                .cmp(&b.theme.name.to_lowercase())
        });
        loaded
    }

    pub(crate) fn load(data_dir: &Path) -> Self {
        let dir = themes_dir(data_dir);
        let signature = Self::signature(&dir);
        Self {
            loaded: Self::read_dir(&dir),
            signature: Some(signature),
        }
    }

    /// Re-read the directory if its listing changed. True when the loaded themes changed.
    pub(crate) fn refresh(&mut self, data_dir: &Path) -> bool {
        let dir = themes_dir(data_dir);
        let signature = Self::signature(&dir);
        if self.signature == Some(signature) {
            return false;
        }
        self.signature = Some(signature);
        let loaded = Self::read_dir(&dir);
        let changed = loaded != self.loaded;
        self.loaded = loaded;
        changed
    }
}
