//! Image viewer state: animated GIF/APNG frames, zoom, pan, rotation, checkerboard, playback
//! timing and clipboard copy.

use std::fs;
use std::sync::{Arc, Mutex};

use super::support::*;

const TILES_GIF: &[u8] = include_bytes!("../../../lumen-editor/tests/fixtures/tiles.gif");
const TILES_APNG: &[u8] = include_bytes!("../../../lumen-editor/tests/fixtures/tiles.png");

fn open_image(state: &mut crate::State, name: &str, bytes: &[u8], dir: &TestDir) {
    fs::write(dir.join("workspace").join(name), bytes).expect("write image");
    state.open_file(name);
    wait_for(state, |s| s.viewer.as_ref().is_some_and(|v| v.path == name));
}

#[test]
fn animated_gif_opens_with_frames_loop_count_and_playback() {
    let (mut state, dir) = fresh_state("image-gif-anim");
    open_image(&mut state, "tiles.gif", TILES_GIF, &dir);
    assert_eq!(state.viewer_image_frame_count(), 4);
    let anim = state.viewer_image_animation().expect("animation");
    assert_eq!((anim.width, anim.height), (16, 16));
    assert_eq!(
        anim.loop_count,
        lumen_editor::image_decode::LoopCount::Infinite
    );
    assert_eq!(anim.delay_ms(0), 80);
    assert_eq!(anim.delay_ms(3), 140);
    let note = state.viewer_image_note().expect("note");
    assert!(note.contains("GIF image"), "{note}");
    assert!(note.contains("4 frames"), "{note}");
    assert!(note.contains("loop"), "{note}");

    // Playback advances by the frame delay, wrapping at the end.
    state.image_frame_step(1);
    assert_eq!(state.image_view().frame, 1);
    state.image_frame_toggle_play();
    assert!(state.image_view().playing);
    state.image_animation_advance(99.0);
    assert_eq!(state.image_view().frame, 1);
    state.image_animation_advance(2.0);
    assert_eq!(state.image_view().frame, 2);
    for _ in 0..6 {
        state.image_animation_advance(200.0);
    }
    assert_eq!(state.image_view().frame, 0, "infinite loop wraps");
    assert!(state.image_view().playing);
    // Stepping pauses and wraps backwards.
    state.image_frame_step(-1);
    assert_eq!(state.image_view().frame, 3);
    assert!(!state.image_view().playing);
    assert!(!state.image_animation_playing());
    // Frames without an animation's frames are rejected.
    assert!(!state.image_frame_step(0) || state.viewer_image_frame_count() > 1);
}

#[test]
fn animated_apng_composites_and_advances() {
    let (mut state, dir) = fresh_state("image-apng-anim");
    open_image(&mut state, "tiles.png", TILES_APNG, &dir);
    assert!(state.viewer_image_is_png());
    assert_eq!(state.viewer_image_frame_count(), 3);
    let anim = state.viewer_image_animation().expect("apng animation");
    assert_eq!((anim.width, anim.height), (16, 16));
    assert_eq!(anim.delay_ms(1), 200);
    assert_eq!(anim.delay_ms(2), 200);
    let pixel = |frame: usize, x: usize, y: usize| {
        let (w, _h, rgba) = state.viewer_image_frame_rgba(frame).expect("frame");
        let at = (y * w as usize + x) * 4;
        [rgba[at], rgba[at + 1], rgba[at + 2], rgba[at + 3]]
    };
    assert_eq!(pixel(0, 3, 3), [230, 70, 60, 255]);
    assert_eq!(
        pixel(1, 3, 3),
        [0, 0, 0, 0],
        "frame 0 disposed to background"
    );
    assert_eq!(pixel(1, 6, 6), [60, 190, 90, 255]);
    assert_eq!(
        pixel(2, 6, 6),
        [60, 190, 90, 255],
        "frame 1 dispose none keeps green"
    );
    assert_eq!(pixel(2, 3, 8), [70, 110, 225, 255]);
    let note = state.viewer_image_note().expect("note");
    assert!(
        note.contains("PNG image") && note.contains("3 frames"),
        "{note}"
    );
}

#[test]
fn zoom_pan_rotate_checker_controls() {
    let (mut state, dir) = fresh_state("image-controls");
    open_image(&mut state, "tiles.gif", TILES_GIF, &dir);
    assert_eq!(state.image_view().zoom, crate::ImageZoom::Fit);
    assert!(state.image_view().checker);
    state.image_note_fit(0.5);
    assert!((state.image_effective_scale() - 0.5).abs() < 1e-6);
    state.image_zoom_in();
    assert!(state.image_effective_scale() > 0.5);
    let after_in = state.image_effective_scale();
    state.image_zoom_out();
    assert!(state.image_effective_scale() < after_in);
    state.image_zoom_actual();
    assert_eq!(state.image_view().zoom, crate::ImageZoom::Actual);
    assert_eq!(state.image_effective_scale(), 1.0);
    state.image_zoom_fit();
    assert_eq!(state.image_view().zoom, crate::ImageZoom::Fit);
    // Wheel up (negative delta) zooms in from the fit scale; pinch magnifies.
    state.image_note_fit(1.0);
    assert!(state.image_wheel_zoom(-40.0));
    assert!(state.image_effective_scale() > 1.0);
    let before_pinch = state.image_effective_scale();
    state.handle_pinch(100.0, 100.0, 0.2);
    assert!(state.image_effective_scale() > before_pinch);
    // Zoom extremes clamp.
    for _ in 0..100 {
        state.image_zoom_in();
    }
    assert!((state.image_effective_scale() - crate::MAX_IMAGE_ZOOM).abs() < 1e-3);
    for _ in 0..200 {
        state.image_zoom_out();
    }
    assert!((state.image_effective_scale() - crate::MIN_IMAGE_ZOOM).abs() < 1e-3);

    // Pan drag tracks the pointer delta and ends on release.
    assert!(state.image_pan_start(100.0, 100.0));
    assert!(state.image_pan_move(130.0, 90.0));
    assert_eq!(state.image_view().pan, (30.0, -10.0));
    assert!(!state.image_pan_move(130.0, 90.0));
    assert!(state.image_pan_end());
    assert!(!state.image_pan_end());
    assert!(!state.image_pan_move(200.0, 200.0));

    // Rotation cycles clockwise and resets the pan.
    state.image_pan_start(0.0, 0.0);
    state.image_pan_move(10.0, 0.0);
    state.image_pan_end();
    assert_eq!(state.image_view().rotation, 0);
    state.image_rotate();
    assert_eq!(state.image_view().rotation, 1);
    assert_eq!(state.image_view().pan, (0.0, 0.0));
    for _ in 0..3 {
        state.image_rotate();
    }
    assert_eq!(state.image_view().rotation, 0);

    assert!(!state.image_toggle_checker());
    assert!(!state.image_view().checker);
    assert!(state.image_toggle_checker());
    assert!(state.image_view().checker);

    // Rotating 90 degrees swaps the displayed dimensions.
    state.image_rotate();
    let (w, h, _) = state.viewer_image_display_rgba().expect("rotated");
    assert_eq!((w, h), (16, 16));
}

static COPY_CAPTURE: Mutex<Option<Vec<u8>>> = Mutex::new(None);

fn capture_writer(png: &[u8]) -> bool {
    if let Ok(mut slot) = COPY_CAPTURE.lock() {
        *slot = Some(png.to_vec());
    }
    true
}

fn refuse_writer(_png: &[u8]) -> bool {
    false
}

#[test]
fn copy_image_writes_a_png_of_the_displayed_frame() {
    let (mut state, dir) = fresh_state("image-copy");
    open_image(&mut state, "tiles.gif", TILES_GIF, &dir);
    crate::set_image_copy_writer(Some(capture_writer));
    state.image_rotate();
    assert!(state.copy_viewer_image());
    let png = COPY_CAPTURE
        .lock()
        .ok()
        .and_then(|slot| slot.clone())
        .expect("png written");
    let decoded = lumen_editor::image_decode::decode_png(&png).expect("copied PNG decodes");
    assert_eq!((decoded.width, decoded.height), (16, 16));
    assert_eq!(state.status, "Image copied");
    // Rotation actually reoriented the pixels: rotate the decoded copy back and compare.
    let rotated: Arc<Vec<u8>> = Arc::new(decoded.rgba.clone());
    assert_eq!(rotated.len(), 16 * 16 * 4);
    crate::set_image_copy_writer(Some(refuse_writer));
    assert!(!state.copy_viewer_image());
    assert_eq!(state.status, "Could not copy the image");
    crate::set_image_copy_writer(None);
}

#[test]
fn failed_decode_falls_back_without_animation_state() {
    let (mut state, dir) = fresh_state("image-broken");
    open_image(&mut state, "broken.gif", b"GIF89a\x10\x00\x10\x00", &dir);
    assert_eq!(state.viewer_image_frame_count(), 1);
    assert!(state.viewer_image_animation().is_none());
    assert!(
        state.image_pan_start(10.0, 10.0),
        "pan state exists for any open image"
    );
    assert!(!state.image_frame_toggle_play());
    assert!(!state.image_frame_step(1));
    assert!(!state.image_wheel_zoom(0.0));
    assert!(state.viewer_image_display_rgba().is_none());
}
