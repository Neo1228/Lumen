//! Keys of the PDF, media and table viewers while the viewer has focus.

use lumen_input::KeyInput;

use crate::State;
use crate::types::FocusArea;

impl State {
    /// Page keys of the PDF viewer, Enter or Space to play media, cell keys of the table.
    /// `true` when the key was used.
    pub(crate) fn viewer_ext_key(&mut self, key: &KeyInput) -> bool {
        if self.preview.viewer.is_none() || self.focus() != FocusArea::Viewer {
            return false;
        }
        if self.table_key(key) {
            return true;
        }
        if self.code.edit_mode || self.code.tools.prompt.is_some() {
            return false;
        }
        if self.viewer_pdf_active() {
            match key {
                KeyInput::PageDown | KeyInput::Right | KeyInput::Down => self.pdf_next(),
                KeyInput::PageUp | KeyInput::Left | KeyInput::Up => self.pdf_prev(),
                KeyInput::Home => self.pdf_first(),
                KeyInput::End => self.pdf_last(),
                KeyInput::Text(text) if text == "+" || text == "=" => self.pdf_zoom_in(),
                KeyInput::Text(text) if text == "-" => self.pdf_zoom_out(),
                KeyInput::Text(text) if text == "0" => self.pdf_zoom_fit_width(),
                KeyInput::Text(text) if text == "t" => self.pdf_toggle_thumbs(),
                _ => return false,
            }
            return true;
        }
        if self.viewer_media_active() {
            return match key {
                KeyInput::Enter => self.media_play(),
                KeyInput::Text(text) if text == " " => self.media_play(),
                _ => false,
            };
        }
        // A binary file shown as hex: Enter hands it to the system's default application.
        if matches!(key, KeyInput::Enter)
            && let Some(path) = self
                .preview
                .viewer
                .as_ref()
                .filter(|viewer| viewer.is_binary && viewer.image_png.is_none())
                .map(|viewer| viewer.path.clone())
        {
            return self.open_in_default_app(&path);
        }
        false
    }
}
