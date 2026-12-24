//! View tests for the WebP preview: a decoded image body, the header note, and the metadata card
//! fallback for a file whose pixels cannot be decoded.

use super::viewer_state;
use super::*;
use crate::view::inspector::viewer::inspector_viewer_body;
use crate::view::inspector::viewer_header::inspector_viewer_header;

const PHOTO: &[u8] = include_bytes!("../../../../../crates/lumen-editor/tests/fixtures/photo.webp");

fn has_key(el: &El, key: &str) -> bool {
    el.key.as_deref() == Some(key) || el.children.iter().any(|child| has_key(child, key))
}

/// The accessible name of the element keyed `key`.
fn label_of(el: &El, key: &str) -> Option<String> {
    if el.key.as_deref() == Some(key) {
        return el.label.as_deref().map(str::to_owned);
    }
    el.children.iter().find_map(|child| label_of(child, key))
}

fn open_webp(name: &str, bytes: &[u8]) -> (TempDir, State) {
    let (dir, mut state) = viewer_state(name, "photo.webp", vec![], true);
    let viewer = state.raw().viewer.as_mut().expect("viewer");
    viewer.is_binary = true;
    viewer.size = bytes.len() as u64;
    viewer.image_png = Some(bytes.to_vec());
    viewer.lines = std::sync::Arc::new(vec!["52 49 46 46".into()]);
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

const TILES_GIF: &[u8] =
    include_bytes!("../../../../../crates/lumen-editor/tests/fixtures/tiles.gif");
const TILES_APNG: &[u8] =
    include_bytes!("../../../../../crates/lumen-editor/tests/fixtures/tiles.png");

fn open_image_file(name: &str, path: &str, bytes: &[u8]) -> (TempDir, State) {
    let (dir, mut state) = viewer_state(name, path, vec![], true);
    let viewer = state.raw().viewer.as_mut().expect("viewer");
    viewer.is_binary = true;
    viewer.size = bytes.len() as u64;
    viewer.image_png = Some(bytes.to_vec());
    viewer.lines = std::sync::Arc::new(vec!["00 01 02".into()]);
    (dir, state)
}

fn body_texts(el: &El) -> Vec<String> {
    let mut texts = Vec::new();
    texts_of(el, &mut texts);
    texts
}

#[test]
fn animated_gif_viewer_shows_transport_and_steps_frames() {
    let (_dir, mut state) = open_image_file("image-anim-view", "tiles.gif", TILES_GIF);
    state.image_frame_step(1);
    let body = inspector_viewer_body(&state, 420.0, 720.0);
    assert!(has_key(&body, "viewer.image"), "picture is painted");
    assert!(has_key(&body, "viewer.image.canvas"));
    assert!(
        has_key(&body, "viewer.image.checker"),
        "transparency checkerboard on by default"
    );
    assert!(has_key(&body, "viewer.image.tools"));
    assert!(has_key(&body, "viewer.image.transport"));
    let texts = body_texts(&body);
    assert!(
        texts.iter().any(|t| t == "2 / 4"),
        "stepped frame: {texts:?}"
    );
    assert_eq!(
        label_of(&body, "viewer.image.tool.play").as_deref(),
        Some("Play"),
        "stepping pauses"
    );
    state.image_frame_toggle_play();
    let body = inspector_viewer_body(&state, 420.0, 720.0);
    assert_eq!(
        label_of(&body, "viewer.image.tool.play").as_deref(),
        Some("Pause"),
        "playing shows pause"
    );
    // Turning the checkerboard off removes the pattern element.
    state.image_toggle_checker();
    let body = inspector_viewer_body(&state, 420.0, 720.0);
    assert!(!has_key(&body, "viewer.image.checker"));
    // Tool buttons all exist.
    for key in [
        "viewer.image.tool.fit",
        "viewer.image.tool.actual",
        "viewer.image.tool.zoom_in",
        "viewer.image.tool.zoom_out",
        "viewer.image.tool.rotate",
        "viewer.image.tool.checker",
        "viewer.image.tool.copy",
        "viewer.image.tool.play",
        "viewer.image.tool.prev",
        "viewer.image.tool.next",
    ] {
        assert!(has_key(&body, key), "missing control {key}");
    }
}

#[test]
fn apng_viewer_decodes_frames_and_reports_zoom() {
    let (_dir, mut state) = open_image_file("image-apng-view", "tiles.png", TILES_APNG);
    let body = inspector_viewer_body(&state, 420.0, 720.0);
    assert!(has_key(&body, "viewer.image"));
    let texts = body_texts(&body);
    assert!(
        texts.iter().any(|t| t == "1 / 3"),
        "apng counter: {texts:?}"
    );
    let header = inspector_viewer_header(&state, 420.0);
    let mut header_texts = Vec::new();
    texts_of(&header, &mut header_texts);
    assert!(
        header_texts.iter().any(|t| t.contains("PNG image")),
        "header note: {header_texts:?}"
    );
    let note = state.viewer_image_note().expect("note");
    assert!(
        note.contains("3 frames") && note.contains("16×16"),
        "note: {note}"
    );
    state.image_zoom_actual();
    let body = inspector_viewer_body(&state, 420.0, 720.0);
    let texts = body_texts(&body);
    assert!(
        texts.iter().any(|t| t.contains("100%")),
        "zoom readout: {texts:?}"
    );
    state.image_rotate();
    let body = inspector_viewer_body(&state, 420.0, 720.0);
    assert!(has_key(&body, "viewer.image.bitmap"));
}
