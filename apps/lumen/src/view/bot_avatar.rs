//! The bot avatar: a rounded tile in a hue derived from the bot id, with its first letter.

use crate::state::bots::{avatar_hue, avatar_letter};
use crate::view::prelude::*;

/// HSL (degrees, 0-1, 0-1) to RGB bytes.
fn hsl(h: f32, s: f32, l: f32) -> (u8, u8, u8) {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = l - c / 2.0;
    let (r, g, b) = match (h / 60.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let byte = |v: f32| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    (byte(r), byte(g), byte(b))
}

/// The avatar of the bot `id` named `name`, `size` px square.
pub(in crate::view) fn avatar(id: &str, name: &str, size: f32) -> El {
    let (r, g, b) = hsl(f32::from(avatar_hue(id)), 0.55, 0.42);
    let letter = avatar_letter(name).to_string();
    row()
        .size(Size::Fixed(size), Size::Fixed(size))
        .fill(Color::rgb(r, g, b))
        .radius((size * 0.28).round())
        .center()
        .child(
            El::text(letter, (size * 0.5).round(), Color::rgb(255, 255, 255))
                .semibold()
                .fit_content()
                .height(Size::Fixed((size * 0.62).round())),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsl_primaries() {
        assert_eq!(hsl(0.0, 1.0, 0.5), (255, 0, 0));
        assert_eq!(hsl(120.0, 1.0, 0.5), (0, 255, 0));
        assert_eq!(hsl(240.0, 1.0, 0.5), (0, 0, 255));
    }
}
