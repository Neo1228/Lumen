//! Blob character avatars: 50 bundled 256px PNGs rasterized from the provided SVG set.
//!
//! Each identity id maps to one blob through a stable FNV-1a hash, so an agent, bot, model or
//! workspace keeps the same character in every surface and across runs.

use std::cell::RefCell;
use std::sync::Arc;

use lumen_framework::Image;

use crate::view::prelude::*;
use crate::view::theme::fg_text;

/// Premultiplied? No: decoded RGBA PNGs at 256×256, embedded so no file I/O happens at runtime.
const BLOBS: [&[u8]; 50] = [
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-01.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-02.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-03.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-04.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-05.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-06.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-07.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-08.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-09.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-10.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-11.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-12.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-13.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-14.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-15.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-16.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-17.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-18.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-19.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-20.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-21.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-22.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-23.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-24.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-25.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-26.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-27.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-28.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-29.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-30.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-31.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-32.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-33.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-34.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-35.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-36.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-37.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-38.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-39.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-40.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-41.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-42.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-43.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-44.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-45.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-46.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-47.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-48.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-49.png"
    )),
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/blobs/png/blob-50.png"
    )),
];

thread_local! {
    static CACHE: RefCell<Vec<Option<Arc<Image>>>> = const { RefCell::new(Vec::new()) };
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Blob number (1..=50) for an identity id. Known vendor aliases use the agent's own id.
#[must_use]
pub(crate) fn blob_number(id: &str) -> usize {
    let raw = id.trim().to_ascii_lowercase();
    let canonical = match raw.as_str() {
        "anthropic" => "claude",
        "openai" => "codex",
        "google" => "gemini",
        "cursor-agent" => "cursor",
        _ => raw.as_str(),
    };
    (fnv1a(canonical.as_bytes()) % BLOBS.len() as u64) as usize + 1
}

fn blob_image(number: usize) -> Option<Arc<Image>> {
    let index = number.saturating_sub(1).min(BLOBS.len() - 1);
    if let Some(cached) = CACHE.with(|cache| cache.borrow().get(index).cloned())
        && let Some(image) = cached
    {
        return Some(image);
    }
    let decoded = lumen_editor::image_decode::decode_png(BLOBS[index]).ok()?;
    let image: Arc<Image> = Image::new(decoded.width, decoded.height, decoded.rgba)?;
    CACHE.with(|cache| {
        let mut cache = cache.borrow_mut();
        if cache.len() < BLOBS.len() {
            cache.resize(BLOBS.len(), None);
        }
        cache[index] = Some(Arc::clone(&image));
    });
    Some(image)
}

/// Blob number for a saved bot avatar string (`blob:NN`), else the id's deterministic blob.
#[must_use]
pub(crate) fn blob_for_avatar(id: &str, avatar: &str) -> usize {
    avatar
        .strip_prefix("blob:")
        .and_then(|raw| raw.parse::<usize>().ok())
        .filter(|n| (1..=BLOBS.len()).contains(n))
        .unwrap_or_else(|| blob_number(id))
}

/// Circular blob avatar for `id`, `size` px across (16..96). `name` is its accessible label.
pub(crate) fn blob_avatar(id: &str, name: &str, size: f32) -> El {
    blob_avatar_with(id, "", name, size)
}

/// Circular blob avatar using a saved `avatar` string when it names a blob, else the id's blob.
pub(crate) fn blob_avatar_with(id: &str, avatar: &str, name: &str, size: f32) -> El {
    let size = size.clamp(12.0, 128.0);
    let number = blob_for_avatar(id, avatar);
    let mut frame = row()
        .size(Size::Fixed(size), Size::Fixed(size))
        .radius((size / 2.0).round())
        .clip()
        .center();
    if let Some(image) = blob_image(number) {
        frame = frame.child(
            El::image(image)
                .size(Size::Fixed(size), Size::Fixed(size))
                .label(name.to_owned()),
        );
    } else {
        frame = frame.fill(t().accent).child(El::text(
            name.chars().next().unwrap_or('?').to_string(),
            size * 0.45,
            fg_text(),
        ));
    }
    frame
}

#[cfg(test)]
mod tests {
    use super::blob_number;

    #[test]
    fn blob_number_is_stable_and_in_range() {
        assert!((1..=50).contains(&blob_number("claude")));
        assert_eq!(blob_number("claude"), blob_number("Anthropic"));
        assert_eq!(blob_number("codex"), blob_number("openai"));
    }
}
