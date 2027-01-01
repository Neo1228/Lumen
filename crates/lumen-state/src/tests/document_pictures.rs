//! What the app itself holds of documents: bounded in bytes, whatever the file says.

use std::fs;
use std::path::Path;

use super::support::*;
use super::viewer_ext::{make_pdf, make_pdf_of, open_pdf};
use crate::viewer_ext::{MAX_PICTURE_BYTES, Outcome};
use crate::{DocumentBitmap, DocumentError, State};

fn opened(tag: &str, data: &[u8], pages: usize) -> (State, TestDir) {
    let (mut state, dir) = open_pdf(tag, data);
    wait_for(&mut state, |s| {
        s.viewer_pdf().is_some_and(|p| p.pages == Some(pages))
    });
    (state, dir)
}

/// What a view of the strip asks for, until all of it is drawn.
fn draw_strip(state: &mut State, visible: usize, pages: usize) {
    state.report_pdf_thumbs_visible(visible);
    let first = state.pdf_first_thumb();
    let shown: Vec<_> = (first + 1..=(first + visible).min(pages)).collect();
    wait_for(state, |s| {
        shown
            .iter()
            .filter(|page| s.pdf_thumb(**page).is_none())
            .count()
            == 0
    });
}

/// A few KB of file: 500 blank pages, each 5 m wide and high.
#[test]
fn a_strip_of_enormous_pages_stays_under_the_limit() {
    let pages = 500;
    let (mut state, _dir) = opened("pdf-strip", &make_pdf_of(pages, 14_400), pages);
    let before = lumen_common::testutil::peak_memory();
    state.pdf_toggle_thumbs();
    state.pdf_note_canvas(700.0, 900.0);
    wait_for(&mut state, |s| s.pdf_page(1, s.pdf_size()).is_some());
    let page = state.pdf_page(1, state.pdf_size()).expect("drawn");
    assert!(page.bitmap.width <= 1536, "{}", page.bitmap.width);
    loop {
        draw_strip(&mut state, 7, pages);
        let first = state.pdf_first_thumb();
        let thumb = state.pdf_thumb(first + 1).expect("drawn");
        assert!((199..=200).contains(&thumb.bitmap.width));
        assert!((199..=200).contains(&thumb.bitmap.height));
        let held = state.code.tools.ext.pdf.picture_bytes();
        assert!(held <= MAX_PICTURE_BYTES, "{held} bytes");
        // Seven rows at a time, as a wheel does.
        if !(0..7).any(|_| state.pdf_scroll_thumbs(-1.0)) {
            break;
        }
        for _ in 0..6 {
            state.pdf_scroll_thumbs(-1.0);
        }
    }
    assert_eq!(state.pdf_first_thumb(), pages - 7, "the end of the strip");
    let grown = lumen_common::testutil::peak_memory().saturating_sub(before);
    assert!(grown < MAX_PICTURE_BYTES as u64, "grew by {grown} bytes");
}

#[test]
fn the_strip_is_full_when_it_is_shown_at_the_last_page() {
    let (mut state, _dir) = opened("pdf-strip-end", &make_pdf(20), 20);
    state.pdf_last();
    state.pdf_toggle_thumbs();
    draw_strip(&mut state, 7, 20);
    assert_eq!(state.pdf_first_thumb(), 13);
    assert_eq!(state.viewer_pdf().expect("pdf").thumb_top, 13);
    assert!(state.pdf_scroll_thumbs(1.0), "one step up moves the strip");
    assert_eq!(state.pdf_first_thumb(), 12);
}

const SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10">
    <rect width="10" height="10"/></svg>"#;

fn open_svg(tag: &str) -> (State, TestDir, String) {
    let (mut state, dir) = fresh_state(tag);
    fs::write(dir.join("workspace").join("a.svg"), SVG).expect("svg");
    state.open_file("a.svg");
    wait_for(&mut state, |s| {
        s.viewer_svg("a.svg", [0; 3])
            .is_some_and(|svg| svg.size.is_some())
    });
    let key = state.viewer_svg("a.svg", [0; 3]).expect("svg").key;
    (state, dir, key)
}

fn fail(state: &mut State, key: &str, size: (u32, u32)) {
    state.apply_ext_outcome(Outcome::SvgRaster {
        key: key.to_owned(),
        size,
        raster: Err(DocumentError::Timeout),
    });
}

#[test]
fn a_size_that_fails_leaves_the_good_picture_and_no_mark_on_a_reopen() {
    let (mut state, _dir, key) = open_svg("svg-good");
    let (good, large) = ((1024, 1024), (2048, 2048));
    assert!(state.svg_bitmap(&key, good.0, good.1).is_some());
    assert!(state.svg_bitmap(&key, large.0, large.1).is_some());
    fail(&mut state, &key, large);
    let held: Option<std::sync::Arc<DocumentBitmap>> = state.svg_bitmap(&key, large.0, large.1);
    assert_eq!(held.expect("the good one").width, 1024);
    let error = |s: &State| s.viewer_svg("a.svg", [0; 3]).and_then(|svg| svg.error);
    assert_eq!(error(&state), Some(DocumentError::Timeout));
    // Zoomed out again the good one is the right one.
    assert!(state.svg_bitmap(&key, good.0, good.1).is_some());
    assert_eq!(error(&state), None);

    assert!(state.svg_bitmap(&key, large.0, large.1).is_some());
    assert_eq!(error(&state), Some(DocumentError::Timeout));
    state.open_file("a.svg");
    wait_for(&mut state, |s| error(s).is_none());
}

#[test]
fn a_drawing_that_left_the_viewer_is_not_kept() {
    let (mut state, dir, key) = open_svg("svg-left");
    fs::write(dir.join("workspace").join("b.txt"), "b").expect("text");
    state.open_file("b.txt");
    wait_for(&mut state, |s| {
        s.preview.viewer.as_ref().is_some_and(|v| v.path == "b.txt")
    });
    state.poll_viewer_ext();
    assert!(!state.code.tools.ext.svg.has_document(&key));
    assert_eq!(state.code.tools.ext.svg.path(), Path::new(""));
}
