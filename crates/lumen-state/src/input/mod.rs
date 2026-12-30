//! Keyboard and pointer input routing.

mod drag_preview;
mod key;
mod key_chat;
mod key_picker;
mod key_terminal;
pub(crate) mod layers;
mod pointer;

#[cfg(test)]
pub(crate) use self::key_chat::EscapeTarget;
