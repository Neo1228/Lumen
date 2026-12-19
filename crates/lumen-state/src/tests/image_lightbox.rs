//! Image lightbox: opening staged and stored images, stepping and closing.

use std::fs;

use super::support::*;
use crate::*;
use lumen_common::hash::sha256_hex;
use lumen_input::KeyInput;
use lumen_provider::{ImageAttachment, base64_encode};

fn staged(state: &mut State, names: &[&str]) {
    for name in names {
        state.pending_images.push(ImageAttachment {
            name: (*name).into(),
            media_type: "image/png".into(),
            data: base64_encode(name.as_bytes()),
        });
    }
}

#[test]
fn staged_images_open_step_and_close_with_the_keyboard() {
    let (mut state, _dir) = fresh_state("lightbox-pending");
    staged(&mut state, &["a.png", "b.png", "c.png"]);
    assert!(!state.image_lightbox_open());
    state.open_pending_image(1);
    let view = state.image_lightbox().expect("open");
    assert_eq!((view.name.as_str(), view.position), ("b.png", (1, 3)));
    assert_eq!(view.bytes.as_slice(), b"b.png");
    state.handle_key(KeyInput::Right);
    assert_eq!(state.image_lightbox().unwrap().name, "c.png");
    state.handle_key(KeyInput::Right);
    assert_eq!(state.image_lightbox().unwrap().name, "a.png");
    state.handle_key(KeyInput::Left);
    assert_eq!(state.image_lightbox().unwrap().name, "c.png");
    state.handle_key(KeyInput::Escape);
    assert!(!state.image_lightbox_open());
    assert!(state.image_lightbox().is_none());
}

#[test]
fn opening_past_the_end_does_nothing() {
    let (mut state, _dir) = fresh_state("lightbox-range");
    staged(&mut state, &["a.png"]);
    state.open_pending_image(3);
    assert!(!state.image_lightbox_open());
}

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
