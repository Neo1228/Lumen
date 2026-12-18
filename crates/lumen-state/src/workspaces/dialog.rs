//! What the sidebar and tab dialogs share: a single-line text field, how keys edit it and which
//! overlay is open.

use lumen_core::textfield::{Lines, TextField};
use lumen_input::KeyInput;

/// The overlay the workspace/tab features have open; at most one at a time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NavOverlay {
    #[default]
    None,
    NewWorkspace,
    Cleanup,
    /// The menu under the terminal header that types a saved command.
    QuickMenu,
    /// The dialog that adds and removes saved commands.
    QuickManage,
    Ports,
    /// The workspace board listing every workspace with its state and quick actions.
    Board,
}

/// Longest text any dialog field takes, in graphemes.
const FIELD_LIMIT: usize = 400;

/// A fresh single-line field.
pub(crate) fn field(text: &str) -> TextField {
    let mut field = TextField::with_text(Lines::Single, text).with_limit(FIELD_LIMIT);
    field.move_doc_end(false);
    field
}

/// A fresh multi-line field (the prompt).
pub(crate) fn multi_field() -> TextField {
    TextField::new(Lines::Multi).with_limit(FIELD_LIMIT * 4)
}

/// Apply an editing key to `field`; true when the key was an editing key (changed or not).
pub(crate) fn edit_field(field: &mut TextField, key: &KeyInput) -> bool {
    crate::composer_field::field::edit_field_key(field, key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_edit_a_field_and_ignore_the_rest() {
        let mut f = field("ab");
        assert!(edit_field(&mut f, &KeyInput::Text("c\u{7}d".to_owned())));
        assert_eq!(f.text(), "abcd");
        assert!(edit_field(&mut f, &KeyInput::Backspace));
        assert!(edit_field(&mut f, &KeyInput::Left));
        assert!(edit_field(&mut f, &KeyInput::Text("X".to_owned())));
        assert_eq!(f.text(), "abXc");
        assert!(!edit_field(&mut f, &KeyInput::Enter));
        assert!(!edit_field(&mut f, &KeyInput::Escape));
    }
}
