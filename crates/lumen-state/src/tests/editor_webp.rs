//! A WebP file opened from the workspace keeps its bytes for the viewer, decodes to RGBA pixels
//! and describes itself in the header note.

use std::fs;

use super::support::*;

/// A 19 x 9 two-colour lossless WebP: white background with a black rectangle.
const TWO_COLOUR_WEBP: &str =
    "5249464626000000574542505650384c190000002f1200020085a2b66da0f227dddfb90188e8ff047017e2539300";

fn webp_bytes() -> Vec<u8> {
    (0..TWO_COLOUR_WEBP.len() / 2)
        .map(|at| u8::from_str_radix(&TWO_COLOUR_WEBP[at * 2..at * 2 + 2], 16).unwrap_or(0))
        .collect()
}

#[test]
fn webp_file_opens_decodes_and_describes_itself() {
    let (mut state, dir) = fresh_state("webp-viewer");
    let bytes = webp_bytes();
    fs::write(dir.join("workspace").join("badge.webp"), &bytes).expect("write webp");
    state.open_file("badge.webp");
    wait_for(&mut state, |s| {
        s.viewer.as_ref().is_some_and(|v| v.path == "badge.webp")
    });
    let viewer = state.viewer.as_ref().expect("viewer");
    assert_eq!(viewer.image_png.as_deref(), Some(bytes.as_slice()));
    assert!(!state.viewer_image_is_png());
    let (width, height, rgba) = state
        .decode_viewer_image(&bytes)
        .expect("WebP decodes for the preview");
    assert_eq!((width, height), (19, 9));
    assert_eq!(rgba.len(), 19 * 9 * 4);
    assert_eq!(&rgba[..4], &[255, 255, 255, 255]);
    assert_eq!(
        state.viewer_image_note().as_deref(),
        Some("WebP image · 19×9 · lossless")
    );
    // A cut-off file is not decodable but still named from its header.
    assert!(state.decode_viewer_image(&bytes[..30]).is_none());
}
