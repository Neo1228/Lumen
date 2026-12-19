//! View tests for the WebP preview: a decoded image body, the header note, and the metadata card
//! fallback for a file whose pixels cannot be decoded.

use super::bench::viewer_state;
use super::*;
use crate::view::inspector::viewer::inspector_viewer_body;
use crate::view::inspector::viewer_header::inspector_viewer_header;

const PHOTO: &[u8] = include_bytes!("../../../../../crates/lumen-editor/tests/fixtures/photo.webp");

fn has_key(el: &El, key: &str) -> bool {
    el.key.as_deref() == Some(key) || el.children.iter().any(|child| has_key(child, key))
}

fn open_webp(name: &str, bytes: &[u8]) -> (TempDir, State) {
    let (dir, mut state) = viewer_state(name, "photo.webp", vec![], true);
    let viewer = state.raw().viewer.as_mut().expect("viewer");
    viewer.is_binary = true;
    viewer.size = bytes.len() as u64;
    viewer.image_png = Some(bytes.to_vec());
    viewer.lines = vec!["52 49 46 46".into()];
    (dir, state)
}

#[test]
fn lossy_webp_with_alpha_renders_as_an_image() {
    let (_dir, state) = open_webp("editor-webp-view", PHOTO);
    let body = inspector_viewer_body(&state, 420.0, 720.0);
    assert!(has_key(&body, "viewer.image"), "decoded preview is painted");
    assert!(!has_key(&body, "viewer.image.meta"), "no metadata card");
    let header = inspector_viewer_header(&state, 420.0);
    let mut texts = Vec::new();
    texts_of(&header, &mut texts);
    assert!(
        texts.iter().any(|text| text.contains("WebP image")),
        "header note: {texts:?}"
    );
}

#[test]
fn truncated_webp_falls_back_to_the_metadata_card() {
    let (_dir, state) = open_webp("editor-webp-cut", &PHOTO[..PHOTO.len() / 2]);
    let body = inspector_viewer_body(&state, 420.0, 720.0);
    assert!(has_key(&body, "viewer.image.meta"));
    assert!(!has_key(&body, "viewer.image"));
}
