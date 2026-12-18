//! Image header metadata for JPEG, GIF and WebP files opened in the viewer. These formats have
//! no in-tree pixel decoder; the viewer shows their header facts instead of a hex dump.

use lumen_editor::image_info::{ImageInfo, format_for_path, image_metadata};

use crate::State;

const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

impl State {
    /// True when the open file's image bytes are a PNG (the one decoded image format).
    pub fn viewer_image_is_png(&self) -> bool {
        self.viewer
            .as_ref()
            .and_then(|viewer| viewer.image_png.as_deref())
            .is_some_and(|bytes| bytes.starts_with(PNG_SIGNATURE))
    }

    /// Header metadata of the open image when it is not a PNG (JPEG, GIF or WebP).
    pub fn viewer_image_info(&self) -> Option<ImageInfo> {
        let viewer = self.viewer.as_ref()?;
        let bytes = viewer.image_png.as_deref()?;
        if bytes.starts_with(PNG_SIGNATURE) {
            return None;
        }
        image_metadata(bytes).or_else(|| format_for_path(&viewer.path))
    }

    /// One-line image description for the viewer header note.
    pub fn viewer_image_note(&self) -> Option<String> {
        self.viewer.as_ref()?;
        if self.viewer_image_is_png() {
            return Some("PNG image".to_owned());
        }
        let info = self.viewer_image_info()?;
        let mut note = format!("{} image", info.format);
        if let Some(dims) = info.dimensions() {
            note.push_str(&format!(" · {dims}"));
        }
        if let Some(detail) = info.detail {
            note.push_str(&format!(" · {detail}"));
        }
        Some(note)
    }
}
