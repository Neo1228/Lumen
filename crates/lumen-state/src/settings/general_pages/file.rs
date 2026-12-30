//! Reading and writing `general.json`.

use crate::persist::SharedSettings;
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
}

impl SharedSettings for GeneralFile {
    const FILE: &'static str = FILE;
    const MAX_BYTES: u64 = MAX_BYTES;

    fn shared_file(&mut self) -> &mut lumen_core::fsutil::SharedFile {
        &mut self.file
    }

    fn parse(text: &str) -> Option<Self> {
        let mut file: Self = serde_json::from_str(text).ok()?;
        file.workspace_dir = placement::normalize_dir(&file.workspace_dir).unwrap_or_default();
        let mut visibility = file.visibility();
        visibility.sanitize();
        file.set_visibility(&visibility);
        Some(file)
    }
}
