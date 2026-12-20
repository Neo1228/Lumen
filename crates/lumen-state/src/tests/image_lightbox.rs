//! Image lightbox: opening staged and stored images, stepping and closing.

use std::fs;

use super::support::*;
use lumen_common::hash::sha256_hex;
use lumen_input::KeyInput;

#[test]
fn stored_images_load_by_hash_and_reject_tampered_files() {
    let (mut state, dir) = fresh_state("lightbox-stored");
    let store = dir.join("data").join("attachments");
    fs::create_dir_all(&store).unwrap();
    let good = b"stored picture".to_vec();
    let sha = sha256_hex(&good);
    fs::write(store.join(&sha), &good).unwrap();
    let bad_sha = sha256_hex(b"other");
    fs::write(store.join(&bad_sha), b"tampered").unwrap();
    state.open_stored_image(vec![("ok.png".into(), sha), ("bad.png".into(), bad_sha)], 0);
    assert_eq!(
        state.image_lightbox().unwrap().bytes.as_slice(),
        good.as_slice()
    );
    state.step_image_lightbox(1);
    assert!(state.image_lightbox_open());
    assert!(state.image_lightbox().is_none(), "hash mismatch is refused");
    state.open_stored_image(vec![("x".into(), "../../etc/passwd".into())], 0);
    assert!(
        state.image_lightbox().is_none(),
        "non-hash names are refused"
    );
}

#[test]
fn zoom_rotate_pan_and_fit_reset_with_the_image() {
    let (mut state, dir) = fresh_state("lightbox-view");
    let store = dir.join("data").join("attachments");
    fs::create_dir_all(&store).unwrap();
    let bytes = b"picture".to_vec();
    let sha = sha256_hex(&bytes);
    fs::write(store.join(&sha), &bytes).unwrap();
    state.open_stored_image(vec![("a.png".into(), sha)], 0);
    let key = |s: &str| KeyInput::Text(s.to_owned());
    assert!(state.lightbox_key(&key("+")));
    assert!((state.image_lightbox().unwrap().zoom - 1.25).abs() < 1e-6);
    state.lightbox_key(&key("+"));
    state.lightbox_key(&key("-"));
    assert!((state.image_lightbox().unwrap().zoom - 1.25).abs() < 1e-6);
    state.lightbox_key(&key("r"));
    assert_eq!(state.image_lightbox().unwrap().quarter_turns, 1);
    state.pan_image_lightbox(30.0, -20.0);
    assert_eq!(state.image_lightbox().unwrap().pan, (30.0, -20.0));
    state.lightbox_key(&key("0"));
    let view = state.image_lightbox().unwrap();
    assert!((view.zoom - 1.0).abs() < 1e-6);
    assert_eq!(view.pan, (0.0, 0.0));
    assert_eq!(view.quarter_turns, 0);
    for _ in 0..40 {
        state.zoom_image_lightbox(1.25);
    }
    assert_eq!(
        state.image_lightbox().unwrap().zoom,
        crate::image_lightbox::LIGHTBOX_ZOOM_MAX
    );
}
