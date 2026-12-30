//! Whether the Markdown preview's front-matter card is open.

use crate::State;

impl State {
    /// Whether the front-matter card above a Markdown preview shows its fields.
    pub fn markdown_front_matter_open(&self) -> bool {
        self.code.tools.md_front_open
    }

    /// Fold or unfold the front-matter card.
    pub fn toggle_markdown_front_matter(&mut self) {
        self.code.tools.md_front_open = !self.code.tools.md_front_open;
        self.mark_dirty();
    }
}
