//! Keyboard and pointer input routing.

mod key;
mod key_chat;
mod key_picker;
mod key_terminal;
mod pointer;

#[cfg(test)]
pub(crate) use self::key_chat::EscapeTarget;
