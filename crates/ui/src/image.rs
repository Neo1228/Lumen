//! Decoded raster images for [`crate::El::image`].

use std::sync::Arc;

/// Largest side accepted (px); bigger images would not fit a GPU texture.
pub const MAX_IMAGE_SIDE: u32 = 8192;

/// Pixels that someone else may hold too.
type Pixels = Arc<dyn AsRef<[u8]> + Send + Sync>;

/// A decoded image: RGBA8, identified by its content so equal
/// images share one GPU texture.
#[derive(Clone)]
pub struct Image {
    width: u32,
    height: u32,
    rgba: Pixels,
    id: u64,
    passing: bool,
}

impl std::fmt::Debug for Image {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Image")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl PartialEq for Image {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id && self.width == other.width && self.height == other.height
    }
}

impl Image {
    /// An image from straight-alpha RGBA8 pixels. `None` when a side is zero or
    /// above [`MAX_IMAGE_SIDE`], or `rgba` is not `width * height * 4` bytes.
    #[must_use]
    pub fn new(width: u32, height: u32, rgba: Vec<u8>) -> Option<Arc<Self>> {
        Self::build(width, height, Arc::new(rgba), false)
    }

    /// An image of premultiplied pixels that stay where they are: drawing it copies none of
    /// them in the app. Its texture is dropped with the first frame that does not show it, so
    /// what the owner of the pixels lets go does not stay on the graphics card.
    #[must_use]
    pub fn shared(width: u32, height: u32, premultiplied: Pixels) -> Option<Arc<Self>> {
        Self::build(width, height, premultiplied, true)
    }

    fn build(width: u32, height: u32, pixels: Pixels, passing: bool) -> Option<Arc<Self>> {
        let rgba = (*pixels).as_ref();
        let expected = u64::from(width) * u64::from(height) * 4;
        if width == 0
            || height == 0
            || width > MAX_IMAGE_SIDE
            || height > MAX_IMAGE_SIDE
            || rgba.len() as u64 != expected
        {
            return None;
        }
        let mut id: u64 = 0xcbf2_9ce4_8422_2325 ^ (u64::from(width) << 32 | u64::from(height));
        for chunk in rgba.chunks(8) {
            let mut word = [0_u8; 8];
            word[..chunk.len()].copy_from_slice(chunk);
            id = (id ^ u64::from_le_bytes(word)).wrapping_mul(0x0100_0000_01b3);
        }
        Some(Arc::new(Self {
            width,
            height,
            rgba: pixels,
            // The same bytes mean other colours when they are premultiplied.
            id: id ^ u64::from(passing),
            passing,
        }))
    }

    /// Width in px.
    #[must_use]
    pub const fn width(&self) -> u32 {
        self.width
    }

    /// Height in px.
    #[must_use]
    pub const fn height(&self) -> u32 {
        self.height
    }

    /// Whether this is from [`Image::shared`]: premultiplied, with a texture for as long as
    /// frames show it.
    #[must_use]
    pub const fn is_passing(&self) -> bool {
        self.passing
    }

    /// RGBA8 pixels, row by row: straight alpha, or premultiplied for [`Self::is_passing`].
    #[must_use]
    pub fn rgba(&self) -> &[u8] {
        (*self.rgba).as_ref()
    }

    /// Content hash: equal pixels, equal id.
    #[must_use]
    pub const fn id(&self) -> u64 {
        self.id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_size_and_hashes_content() {
        assert!(Image::new(0, 4, vec![]).is_none());
        assert!(Image::new(2, 2, vec![0; 15]).is_none());
        assert!(Image::new(MAX_IMAGE_SIDE + 1, 1, vec![]).is_none());
        let a = Image::new(1, 2, vec![1, 2, 3, 4, 5, 6, 7, 8]).unwrap();
        let b = Image::new(1, 2, vec![1, 2, 3, 4, 5, 6, 7, 8]).unwrap();
        let c = Image::new(1, 2, vec![1, 2, 3, 4, 5, 6, 7, 9]).unwrap();
        assert_eq!(a.id(), b.id());
        assert_ne!(a.id(), c.id());
        assert_eq!(a, b);
        assert_ne!(a, c);
    }
}
