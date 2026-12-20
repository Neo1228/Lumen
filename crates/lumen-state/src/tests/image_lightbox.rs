//! Image lightbox: opening staged and stored images, stepping and closing.

use std::fs;

use super::support::*;
use lumen_common::hash::sha256_hex;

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
