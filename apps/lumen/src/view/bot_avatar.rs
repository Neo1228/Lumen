//! The bot avatar: a rounded tile in a hue derived from the bot id, with its first letter.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use lumen_framework::Image;
use lumen_state::view_jobs::LoadCache;

use crate::view::prelude::*;

type Key = (PathBuf, Option<u64>);

thread_local! {
    static AVATARS: RefCell<LoadCache<Key, Option<Arc<Image>>>> =
        const { RefCell::new(LoadCache::new(32)) };
}

fn decode_avatar(path: &Path) -> Option<Arc<Image>> {
    let bytes = std::fs::read(path).ok()?;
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
}

/// The decoded avatar at `path`; `None` while it loads or when it cannot be decoded.
fn avatar_image(path: &Path) -> Option<Arc<Image>> {
    let modified = std::fs::metadata(path)
        .ok()
        .and_then(|meta| meta.modified().ok())
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_nanos() as u64);
    let owned = path.to_path_buf();
    AVATARS.with(|cache| {
        cache
            .borrow_mut()
            .get((owned.clone(), modified), move || decode_avatar(&owned))
    })
}

/// The uploaded avatar of a bot when it has one, else the generated letter tile.
pub(in crate::view) fn avatar_for_bot(state: &State, id: &str, name: &str, size: f32) -> El {
    let avatar = state
        .bots_list()
        .iter()
        .find(|bot| bot.id == id)
        .map_or("", |bot| bot.avatar.as_str());
    if !avatar.starts_with("blob:")
        && let Some(path) = state.bots_avatar_path(id)
        && let Some(image) = avatar_image(&path)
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
    crate::view::widgets::blob::blob_avatar_with(id, avatar, name, size)
}

/// HSL (degrees, 0-1, 0-1) to RGB bytes.
#[cfg(test)]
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

/// The avatar of the bot `id` named `name`, `size` px square: its bundled blob character.
pub(in crate::view) fn avatar(id: &str, name: &str, size: f32) -> El {
    crate::view::widgets::blob::blob_avatar(id, name, size)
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
