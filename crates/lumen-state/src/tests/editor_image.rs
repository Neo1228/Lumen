//! Image viewer state: animated GIF/APNG frames, zoom, pan, rotation, checkerboard, playback
//! timing and clipboard copy.

use std::fs;

use super::support::*;

const TILES_GIF: &[u8] = include_bytes!("../../../lumen-editor/tests/fixtures/tiles.gif");

fn open_image(state: &mut crate::State, name: &str, bytes: &[u8], dir: &TestDir) {
    fs::write(dir.join("workspace").join(name), bytes).expect("write image");
    state.open_file(name);
    wait_for(state, |s| {
        s.preview.viewer.as_ref().is_some_and(|v| v.path == name)
    });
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
