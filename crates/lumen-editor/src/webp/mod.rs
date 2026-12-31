//! WebP behaviour: reference pixels, hostile headers and damaged input through the shared decoder.

mod fixtures;
mod tests;

use crate::image_decode::{DecodeError as Error, decode_webp as decode};
