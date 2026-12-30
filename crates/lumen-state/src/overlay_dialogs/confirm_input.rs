//! Editing the one-line field of a rename dialog.

use super::*;

pub(super) fn fresh_field(text: &str) -> (String, usize) {
    let text = text.chars().take(120).collect::<String>();
    let cursor = text.len();
    (text, cursor)
}

pub(super) fn previous_boundary(text: &str, cursor: usize) -> usize {
    text[..cursor.min(text.len())]
        .char_indices()
        .next_back()
        .map_or(0, |(index, _)| index)
}

pub(super) fn next_boundary(text: &str, cursor: usize) -> usize {
    let cursor = cursor.min(text.len());
    text[cursor..]
        .char_indices()
        .nth(1)
        .map_or(text.len(), |(index, _)| cursor + index)
}

/// Edit a rename input by one key. Returns true when the key was an editing key.
pub(super) fn edit_confirm_input(input: &mut String, cursor: &mut usize, key: &KeyInput) -> bool {
    let len = input.len();
    *cursor = (*cursor).min(len);
    match key {
        KeyInput::Backspace => {
            if *cursor > 0 {
                let start = previous_boundary(input, *cursor);
                input.replace_range(start..*cursor, "");
                *cursor = start;
            }
            true
        }
        KeyInput::Delete => {
            if *cursor < len {
                let end = next_boundary(input, *cursor);
                input.replace_range(*cursor..end, "");
            }
            true
        }
        KeyInput::Left => {
            *cursor = previous_boundary(input, *cursor);
            true
        }
        KeyInput::Right => {
            *cursor = next_boundary(input, *cursor);
            true
        }
        KeyInput::Home => {
            *cursor = 0;
            true
        }
        KeyInput::End => {
            *cursor = len;
            true
        }
        KeyInput::SelectAll => {
            *cursor = len;
            true
        }
        KeyInput::Text(text) if !text.chars().any(char::is_control) => {
            if len < 240 {
                input.insert_str(*cursor, text);
                *cursor += text.len();
            }
            true
        }
        _ => false,
    }
}
