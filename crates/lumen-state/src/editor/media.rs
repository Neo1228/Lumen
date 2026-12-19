//! Image previews for JPEG, GIF and WebP (decoded in-tree) and header metadata for any image whose
//! pixels cannot be decoded.

use lumen_editor::image_info::{ImageInfo, format_for_path, image_metadata};

use crate::State;

const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

impl State {
    /// True when the open file's image bytes are a PNG (decoded by the render crate).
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

impl State {
    /// Decode JPEG, GIF or WebP bytes for the viewer preview: `(width, height, straight RGBA8)`.
    /// PNG is decoded by the render crate; other formats return `None`.
    #[must_use]
    pub fn decode_viewer_image(&self, bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
        let decoded = lumen_editor::image_decode::decode_image(bytes).ok()??;
        Some((decoded.width, decoded.height, decoded.rgba))
    }
}
