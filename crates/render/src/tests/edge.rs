//! Degenerate sizes, non-finite scene values, readback alignment, bounded caches.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests assert by unwrapping"
)]

use lumen_ui::Scene;

use crate::error::RenderError;
use crate::headless::{padded_row_bytes, render_headless};

#[test]
fn oversized_snapshot_is_an_error_not_a_wgpu_abort() {
    // 100_000 px exceeds every adapter's max_texture_dimension_2d.
    let scene = Scene::default();
    for (w, h) in [(100_000, 8), (8, 100_000), (u32::MAX, 1)] {
        match render_headless(&scene, w, h) {
            Err(RenderError::InvalidSize { width, height, max }) => {
                assert_eq!((width, height), (w, h));
                assert!(max >= 1);
            }
            Err(RenderError::Adapter(_) | RenderError::Device(_)) => {}
            other => panic!("{w}x{h}: {other:?}"),
        }
    }
}

#[test]
fn padded_rows_are_aligned_and_overflow_is_reported() {
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    for width in [1_u32, 2, 3, 63, 64, 65, 100, 255, 256, 1000] {
        let padded = padded_row_bytes(width).unwrap();
        assert_eq!(padded % align, 0, "width {width}");
        assert!(
            padded >= width * 4 && padded < width * 4 + align,
            "width {width}"
        );
    }
    assert_eq!(padded_row_bytes(u32::MAX), None);
    assert_eq!(padded_row_bytes(u32::MAX / 4 + 1), None);
}
