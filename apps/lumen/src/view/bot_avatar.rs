//! The bot avatar: a rounded tile in a hue derived from the bot id, with its first letter.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use lumen_framework::Image;

use crate::state::bots::{avatar_hue, avatar_letter};
use crate::view::prelude::*;

type Cached = (PathBuf, Option<u64>, f32, Option<Arc<Image>>);

thread_local! {
    static AVATARS: RefCell<Vec<Cached>> = const { RefCell::new(Vec::new()) };
}

fn decode_avatar(path: &Path) -> Option<Arc<Image>> {
    if let Ok(bytes) = std::fs::read(path) {
        let decoded = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            lumen_editor::image_decode::decode_png(&bytes).ok()
        } else if bytes.starts_with(b"\xff\xd8\xff") {
            lumen_editor::image_decode::decode_jpeg(&bytes).ok()
        } else if bytes.starts_with(b"GIF8") {
            lumen_editor::image_decode::decode_gif(&bytes).ok()
        } else if bytes.starts_with(b"RIFF") {
            lumen_editor::image_decode::decode_webp(&bytes).ok()
        } else {
            None
        }?;
        Image::new(decoded.width, decoded.height, decoded.rgba)
    } else {
        None
    }
}

fn avatar_image(path: &Path, size: f32) -> Option<Arc<Image>> {
    let modified = std::fs::metadata(path)
        .ok()
        .and_then(|meta| meta.modified().ok())
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_nanos() as u64);
    if let Some((_, _, cached_size, image)) = AVATARS.with(|cache| {
        cache
            .borrow()
            .iter()
            .find(|(known, stamp, known_size, _)| {
                known == path && *stamp == modified && *known_size == size
            })
            .cloned()
    }) {
        return image;
    }
    let image = decode_avatar(path);
    AVATARS.with(|cache| {
        let mut cache = cache.borrow_mut();
        cache.retain(|(known, _, _, _)| known != path);
        cache.push((path.to_path_buf(), modified, size, image.clone()));
        while cache.len() > 32 {
            cache.remove(0);
        }
    });
    image
}

/// The uploaded avatar of a bot when it has one, else the generated letter tile.
pub(in crate::view) fn avatar_for_bot(state: &State, id: &str, name: &str, size: f32) -> El {
    if let Some(path) = state.bots_avatar_path(id)
        && let Some(image) = avatar_image(&path, size)
    {
        return row()
            .size(Size::Fixed(size), Size::Fixed(size))
            .clip()
            .radius((size * 0.28).round())
            .child(
                El::image(image)
                    .size(Size::Fixed(size), Size::Fixed(size))
                    .label(name.to_owned()),
            );
    }
    avatar(id, name, size)
}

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
    // Letter size and line height sit on the interface type scale (ratio 1.4 to 1.5).
    let (font, line) = if size <= 18.0 {
        (10.0, 14.0)
    } else if size <= 24.0 {
        (11.0, 16.0)
    } else if size <= 44.0 {
        (16.0, 24.0)
    } else {
        (24.0, 36.0)
    };
    row()
        .size(Size::Fixed(size), Size::Fixed(size))
        .fill(Color::rgb(r, g, b))
        .radius((size * 0.28).round())
        .center()
        .child(
            El::text(letter, font, Color::rgb(255, 255, 255))
                .semibold()
                .size(Size::Fixed(font * 1.4), Size::Fixed(line)),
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
