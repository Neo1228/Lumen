//! Reading and writing `general.json`.

use std::path::Path;

use lumen_workspace::placement;

use super::{FILE, GeneralFile, MAX_BYTES};

impl GeneralFile {
    pub(crate) fn load(dir: &Path) -> Self {
        let path = dir.join(FILE);
        let mut file: Self = match crate::persist::read_capped_at(&path, MAX_BYTES) {
            Ok(text) => Self::parse(&text).unwrap_or_else(|| {
                lumen_core::fsutil::preserve_corrupt(&path);
                Self::default()
            }),
            Err(_) => Self::default(),
        };
        file.file = lumen_core::fsutil::SharedFile::read(&path, &file);
        file
    }

    fn parse(text: &str) -> Option<Self> {
        let mut file: Self = serde_json::from_str(text).ok()?;
        file.workspace_dir = placement::normalize_dir(&file.workspace_dir).unwrap_or_default();
        let mut visibility = file.visibility();
        visibility.sanitize();
        file.set_visibility(&visibility);
        Some(file)
    }

    /// Write the settings, keeping what other windows changed since they were last read.
    pub(in super::super) fn save(&mut self, dir: &Path) -> Result<(), String> {
        let mut file = std::mem::take(&mut self.file);
        let saved = file.save(&dir.join(FILE), MAX_BYTES, self, Self::parse);
        self.file = file;
        saved.map_err(|err| err.to_string())
    }

    /// Take over what another window saved; true when something changed.
    pub(in super::super) fn refresh(&mut self, dir: &Path) -> bool {
        let mut file = std::mem::take(&mut self.file);
        let changed = file.refresh(&dir.join(FILE), MAX_BYTES, self, Self::parse);
        self.file = file;
        changed
    }
}
