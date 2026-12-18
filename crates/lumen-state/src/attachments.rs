//! Pending image attachments in the composer: dropped or pasted image paths become base64 vision
//! attachments for the next user turn, shown as chips above the text field.

use std::path::Path;

use lumen_provider::{
    ImageAttachment, MAX_IMAGES_PER_MESSAGE, attachment_from_path, is_image_path,
};

use crate::State;
use crate::status::StatusMessage;
use crate::types::FocusArea;

/// Height reserved above the field when at least one image is staged (chip row plus card gap).
pub const COMPOSER_CHIPS_H: f32 = 32.0;

impl State {
    /// Images staged for the next turn.
    pub fn pending_images(&self) -> &[ImageAttachment] {
        &self.pending_images
    }

    /// Height the composer reserves for image chips.
    pub(crate) fn composer_chips_h(&self) -> f32 {
        if self.pending_images.is_empty() {
            0.0
        } else {
            COMPOSER_CHIPS_H
        }
    }

    /// Attach an image file (PNG, JPEG, GIF or WebP, at most 4 MiB each and 4 per message).
    /// Returns false and shows why on failure.
    pub fn attach_image_path(&mut self, path: &Path) -> bool {
        if self.pending_images.len() >= MAX_IMAGES_PER_MESSAGE {
            self.status = StatusMessage::info(format!(
                "At most {MAX_IMAGES_PER_MESSAGE} images per message"
            ));
            return false;
        }
        match attachment_from_path(path) {
            Ok(image) => {
                let name = image.name.clone();
                self.pending_images.push(image);
                self.set_focus(FocusArea::Chat);
                self.status = StatusMessage::success(format!("Attached image {name}"));
                self.mark_dirty();
                true
            }
            Err(reason) => {
                self.status = StatusMessage::info(format!("Image not attached: {reason}"));
                false
            }
        }
    }

    /// Remove one staged image chip.
    pub fn remove_pending_image(&mut self, index: usize) {
        if index < self.pending_images.len() {
            self.pending_images.remove(index);
            self.mark_dirty();
        }
    }

    /// Drop every staged image.
    pub fn clear_pending_images(&mut self) {
        self.pending_images.clear();
        self.mark_dirty();
    }

    /// True when pasted text is a path to an existing image file (whole paste, not typing).
    pub(crate) fn paste_image_path(&mut self, text: &str) -> bool {
        let trimmed = text.trim();
        if trimmed.is_empty()
            || trimmed.len() > 1024
            || trimmed.contains(['\n', '\r'])
            || !is_image_path(Path::new(trimmed))
        {
            return false;
        }
        let path = Path::new(trimmed);
        if path.is_file() {
            return self.attach_image_path(path);
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumen_core::testutil::TestDir;

    fn state(tag: &str) -> (State, TestDir) {
        let dir = TestDir::with_prefix("lumen-attach", tag).canonical();
        let workspace = dir.join("workspace");
        let _ = std::fs::create_dir_all(&workspace);
        let mut state = State::new_with_data_dir(dir.join("data"));
        state.set_workspace(&workspace);
        (state, dir)
    }

    fn png_path(dir: &TestDir, name: &str) -> std::path::PathBuf {
        let path = dir.join("workspace").join(name);
        std::fs::write(&path, b"\x89PNG\r\n\x1a\nframe").expect("write png");
        path
    }

    #[test]
    fn image_paths_attach_as_pending_images_with_composer_chips() {
        let (mut state, dir) = state("attach");
        let path = png_path(&dir, "shot.png");
        let before = state.composer_geometry(400.0, 400.0).row_h();
        assert!(state.attach_image_path(&path));
        assert_eq!(state.pending_images().len(), 1);
        assert_eq!(state.pending_images()[0].media_type, "image/png");
        assert_eq!(state.pending_images()[0].name, "shot.png");
        assert_eq!(
            state.composer_geometry(400.0, 400.0).row_h(),
            before + COMPOSER_CHIPS_H
        );
        // Pasting the path as one text event attaches instead of inserting the path.
        let second = png_path(&dir, "second.png");
        state.handle_key(lumen_input::KeyInput::Text(second.display().to_string()));
        assert_eq!(state.pending_images().len(), 2);
        assert!(
            state.draft.is_empty(),
            "pasted path was inserted: {}",
            state.draft
        );
        state.remove_pending_image(0);
        assert_eq!(state.pending_images().len(), 1);
        assert_eq!(state.pending_images()[0].name, "second.png");
        // Ordinary text still goes to the draft.
        state.handle_key(lumen_input::KeyInput::Text("hello".into()));
        assert_eq!(state.draft, "hello");
    }

    #[test]
    fn dropped_image_files_attach_and_bad_or_excess_images_are_refused() {
        let (mut state, dir) = state("drop");
        let path = png_path(&dir, "dropped.png");
        state.attach_dropped_path(&path);
        assert_eq!(state.pending_images().len(), 1);
        assert!(state.draft.is_empty());

        let not_image = dir.join("workspace").join("notes.txt");
        std::fs::write(&not_image, "text").expect("write text");
        assert!(!state.attach_image_path(&not_image));
        assert_eq!(state.pending_images().len(), 1);

        let bad = dir.join("workspace").join("fake.png");
        std::fs::write(&bad, b"not a png").expect("write bad");
        assert!(!state.attach_image_path(&bad));

        for index in 0..3 {
            let path = png_path(&dir, &format!("more-{index}.png"));
            assert!(state.attach_image_path(&path), "image {index}");
        }
        assert_eq!(state.pending_images().len(), MAX_IMAGES_PER_MESSAGE);
        let extra = png_path(&dir, "overflow.png");
        assert!(!state.attach_image_path(&extra));
        assert_eq!(state.pending_images().len(), MAX_IMAGES_PER_MESSAGE);
    }

    #[test]
    fn image_only_turn_is_sent_with_images() {
        let (mut state, dir) = state("send");
        let path = png_path(&dir, "chat.png");
        assert!(state.attach_image_path(&path));
        state.draft = "   ".into();
        // An unavailable model makes the turn fail before sending: the image must be kept.
        state.provider = "missing-provider".into();
        state.model = "missing-model".into();
        state.submit();
        assert_eq!(state.pending_images().len(), 1);
        assert!(!state.pending_images()[0].data.is_empty());
    }
}
