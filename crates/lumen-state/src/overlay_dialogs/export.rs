//! The export dialog.

use super::*;

/// Session export dialog.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExportDialog {
    pub open: bool,
    pub title: String,
    pub messages: usize,
    pub characters: usize,
    pub path: String,
    /// Hide secrets and home paths in the written file (on whenever the dialog opens).
    pub redact: bool,
}

impl State {
    // ---- session export ------------------------------------------------------------

    /// Open the export dialog for the active session.
    pub fn open_export_dialog(&mut self) {
        let Some(session) = self.active_session() else {
            self.status = StatusMessage::info(tr("overlay.export.no_session"));
            return;
        };
        let title = session.title.clone();
        let messages = session.messages.len();
        let characters: usize = session
            .messages
            .iter()
            .map(|msg| msg.text.chars().count())
            .sum();
        let path = self
            .host
            .data_dir
            .join("exports")
            .join(format!("{}-transcript.md", export_slug(&title)))
            .display()
            .to_string();
        self.close_other_modals();
        self.app.overlay_dialogs.export = ExportDialog {
            open: true,
            title,
            messages,
            characters,
            path,
            redact: true,
        };
    }

    pub fn export_toggle_redact(&mut self) {
        self.app.overlay_dialogs.export.redact = !self.app.overlay_dialogs.export.redact;
    }

    pub fn export_cancel(&mut self) {
        self.app.overlay_dialogs.export.open = false;
    }

    /// Write the transcript where the dialog says it will go.
    pub fn export_accept(&mut self) {
        self.app.overlay_dialogs.export.open = false;
        self.export_transcript("", self.app.overlay_dialogs.export.redact);
    }

    pub(super) fn export_key(&mut self, key: &KeyInput) -> bool {
        match key {
            KeyInput::Escape => self.export_cancel(),
            KeyInput::Enter => self.export_accept(),
            KeyInput::Text(text) if text == " " => self.export_toggle_redact(),
            _ => {}
        }
        true
    }
}

/// Lowercase dash-separated slug for an export file name.
pub(super) fn export_slug(title: &str) -> String {
    let slug: String = title
        .chars()
        .map(|c| {
            if c.is_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        "session".to_owned()
    } else {
        trimmed.chars().take(48).collect()
    }
}
