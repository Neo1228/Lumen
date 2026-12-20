//! ChatAgents: scenes for `lumen --scene <name>`.
//!
//! Only the ChatAgents owner edits this file. Add `("name", |state| state.scene_x())` rows to
//! [`SCENES`] and write the `impl State` helper below the table.

use super::super::SceneBuilder;
use crate::State;

/// A 40x24 PNG picture for the lightbox scene (generated stripes, no external files).
const LIGHTBOX_PNG: &str = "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";

pub(super) const SCENES: &[(&str, SceneBuilder)] =
    &[("chat-lightbox", |state| state.scene_chat_lightbox())];

impl State {
    /// Scene: the image lightbox over the chat, zoomed and rotated once, with its controls.
    pub(crate) fn scene_chat_lightbox(&mut self) {
        self.scene_chat_rich();
        self.pending_images.push(lumen_provider::ImageAttachment {
            name: "diagram.png".into(),
            media_type: "image/png".into(),
            data: LIGHTBOX_PNG.into(),
        });
        self.open_pending_image(0);
        self.zoom_image_lightbox(1.25);
        self.rotate_image_lightbox(true);
    }
}
