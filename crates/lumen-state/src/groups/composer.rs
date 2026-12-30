//! The unsent message and everything that feeds it.

use std::time::Instant;

use crate::attach_picker;
use crate::chat_mention;
use crate::clipboard_image;
use crate::composer_field;
use crate::dictation;
use crate::draft;
use crate::slash_popup;

/// The unsent message and everything that feeds it.
pub(crate) struct Composer {
    pub(crate) draft: String,
    pub(crate) cursor: usize,
    pub(crate) preedit: String,
    /// Composer voice dictation: backends, recording/transcription pipeline and input level.
    pub(crate) dictation: dictation::DictationState,
    pub(crate) draft_dirty: bool,
    pub(crate) fields: composer_field::FieldAux,
    /// Images staged in the composer for the next user turn.
    pub(crate) pending_images: Vec<lumen_provider::ImageAttachment>,
    /// Unsent input of the sessions that are not on screen.
    pub(crate) parked_drafts: Vec<draft::ParkedDraft>,
    pub(crate) last_autosave: Instant,
    /// Off-thread clipboard image export result.
    pub(crate) clipboard_image: clipboard_image::ClipboardImage,
    /// Open native file chooser behind the composer's + button.
    pub(crate) attach_picker: attach_picker::AttachPicker,
    /// Slash suggestion popover selection and dynamic row cache.
    pub(crate) slash_popup: slash_popup::SlashPopupState,
    pub(crate) mention_popup: chat_mention::MentionPopupState,
}

impl Composer {
    pub(crate) fn new() -> Self {
        Self {
            draft: String::new(),
            cursor: 0,
            preedit: String::new(),
            dictation: dictation::DictationState::default(),
            draft_dirty: false,
            fields: composer_field::FieldAux::new(),
            pending_images: Vec::new(),
            parked_drafts: Vec::new(),
            last_autosave: Instant::now(),
            clipboard_image: clipboard_image::ClipboardImage::default(),
            attach_picker: attach_picker::AttachPicker::default(),
            slash_popup: slash_popup::SlashPopupState::default(),
            mention_popup: chat_mention::MentionPopupState::default(),
        }
    }

    /// Put the caret after the draft, as text handed to the composer does.
    pub(crate) fn caret_to_end(&mut self) {
        self.cursor = self.draft.len();
    }
}
