//! What the shown image file says about itself, read once per file revision.

use lumen_editor::image_decode::info::{ImageInfo, format_for_path, image_metadata};

use super::media::PNG_SIGNATURE;
use crate::State;

/// `(path, viewer revision, facts)` of the image last asked about.
pub(crate) type ImageInfoCache = std::cell::RefCell<Option<(String, u64, Option<ImageInfo>)>>;

impl State {
    /// Header metadata of the open image when it is not a PNG (JPEG, GIF or WebP).
    pub fn viewer_image_info(&self) -> Option<ImageInfo> {
        let viewer = self.preview.viewer.as_ref()?;
        let bytes = viewer.image_png.as_deref()?;
        if bytes.starts_with(PNG_SIGNATURE) {
            return None;
        }
        let mut cache = self.code.tools.image_info.borrow_mut();
        if let Some((path, rev, info)) = cache.as_ref()
            && *path == viewer.path
            && *rev == viewer.rev
        {
            return *info;
        }
        let info = image_metadata(bytes).or_else(|| format_for_path(&viewer.path));
        *cache = Some((viewer.path.clone(), viewer.rev, info));
        info
    }
}
