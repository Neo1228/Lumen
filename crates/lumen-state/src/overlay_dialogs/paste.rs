//! The large paste dialog.

use super::*;

/// A paste longer than this is offered as a file instead of flooding the composer.
pub const LARGE_PASTE_CHARS: usize = 8_000;

/// Characters of the pasted text shown in the preview.
pub const LARGE_PASTE_PREVIEW_CHARS: usize = 420;

/// The paste dialog's choice that puts the text into the draft: the last button, and where
/// focus starts.
const PASTE_INSERT: usize = 2;

/// Large paste review card.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LargePaste {
    pub open: bool,
    pub text: String,
    pub focus: usize,
}

impl State {
    // ---- large paste ---------------------------------------------------------------

    /// Intercept a long paste before it reaches the draft; opens the review card.
    pub(crate) fn handle_large_paste(&mut self, text: &str) -> bool {
        if text.chars().count() <= LARGE_PASTE_CHARS {
            return false;
        }
        self.close_other_modals();
        self.app.overlay_dialogs.large_paste = LargePaste {
            open: true,
            text: text.to_owned(),
            focus: PASTE_INSERT,
        };
        true
    }

    /// Visible preview of the pending large paste (newlines kept, tail elided).
    pub fn large_paste_preview(&self) -> String {
        let text = &self.app.overlay_dialogs.large_paste.text;
        let mut preview: String = text.chars().take(LARGE_PASTE_PREVIEW_CHARS).collect();
        if text.chars().count() > LARGE_PASTE_PREVIEW_CHARS {
            preview.push('…');
        }
        preview
    }

    pub fn large_paste_info(&self) -> (usize, usize) {
        let text = &self.app.overlay_dialogs.large_paste.text;
        (text.chars().count(), text.lines().count().max(1))
    }

    pub fn large_paste_cancel(&mut self) {
        self.app.overlay_dialogs.large_paste = LargePaste::default();
    }

    /// Insert the whole text into the composer.
    pub fn large_paste_insert(&mut self) {
        let text = std::mem::take(&mut self.app.overlay_dialogs.large_paste.text);
        self.app.overlay_dialogs.large_paste = LargePaste::default();
        self.insert_draft(&text);
    }

    /// Save the paste as a file in the data directory and put its path in the draft.
    pub fn large_paste_save_file(&mut self) {
        let text = std::mem::take(&mut self.app.overlay_dialogs.large_paste.text);
        self.app.overlay_dialogs.large_paste = LargePaste::default();
        let dir = self.host.data_dir.join("pastes");
        let name = format!(
            "paste-{}.txt",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs())
        );
        let path = dir.join(name);
        let written = fs::create_dir_all(&dir)
            .and_then(|()| lumen_core::fsutil::write_atomic(&path, text.as_bytes()));
        match written {
            Ok(()) => {
                let shown = path.display().to_string();
                self.insert_draft(&shown);
                self.status = StatusMessage::success(tr_args(
                    "overlay.paste.saved",
                    &[("path", Arg::Str(&shown))],
                ));
            }
            Err(err) => {
                self.status = StatusMessage::error(tr_args(
                    "overlay.paste.save_failed",
                    &[("err", Arg::Str(&err.to_string()))],
                ));
            }
        }
    }

    pub(super) fn large_paste_key(&mut self, key: &KeyInput) -> bool {
        let choices = 3usize;
        match key {
            KeyInput::Escape => self.large_paste_cancel(),
            KeyInput::Tab | KeyInput::Right => {
                let paste = &mut self.app.overlay_dialogs.large_paste;
                paste.focus = (paste.focus + 1) % choices;
            }
            KeyInput::BackTab | KeyInput::Left => {
                let paste = &mut self.app.overlay_dialogs.large_paste;
                paste.focus = (paste.focus + choices - 1) % choices;
            }
            KeyInput::Enter => match self.app.overlay_dialogs.large_paste.focus {
                0 => self.large_paste_save_file(),
                1 => self.large_paste_cancel(),
                _ => self.large_paste_insert(),
            },
            KeyInput::Text(text) if text == " " => match self.app.overlay_dialogs.large_paste.focus
            {
                0 => self.large_paste_save_file(),
                1 => self.large_paste_cancel(),
                _ => self.large_paste_insert(),
            },
            _ => {}
        }
        true
    }
}
