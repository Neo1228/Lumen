//! The clipboard as a seam: production writes the system clipboard, a test installs a recorder
//! (`State::set_clipboard_backend`) and reads what each Copy button, key and menu row wrote.

use crate::State;

/// Where "Copy ..." actions put text.
pub trait Clipboard {
    /// Replace the clipboard text. False when the clipboard is unavailable.
    fn set_text(&self, text: &str) -> bool;

    /// The clipboard's text (`"+p` in the editor). Backends that cannot read return `None`.
    fn text(&self) -> Option<String> {
        None
    }
}

/// The operating-system clipboard (through `lumen_input`).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct SystemClipboard;

impl Clipboard for SystemClipboard {
    fn set_text(&self, text: &str) -> bool {
        lumen_input::set_clipboard(text)
    }

    fn text(&self) -> Option<String> {
        lumen_input::clipboard_text()
    }
}

impl State {
    /// Replace the clipboard backend (tests record instead of touching the system clipboard).
    pub fn set_clipboard_backend(&mut self, backend: Box<dyn Clipboard>) {
        self.host.clipboard = backend;
    }

    /// Put `text` on the clipboard; false when it is unavailable.
    pub(crate) fn clipboard_set(&self, text: &str) -> bool {
        self.host.clipboard.set_text(text)
    }
}
