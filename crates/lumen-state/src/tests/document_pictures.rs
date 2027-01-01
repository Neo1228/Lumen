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

/// What the app may hold of documents in all, as `docs/architecture/security.md` says.
const MAX_HELD: u64 = 512 * 1024 * 1024;
/// Set for the process that [`enormous_pages_stay_under_the_limit`] starts.
const ALONE: &str = "LUMEN_TEST_ENORMOUS_PAGES";

/// In a process of its own: the peak of one that ran other tests says nothing.
#[test]
fn enormous_pages_stay_under_the_limit() {
    let name = "tests::document_pictures::enormous_pages_stay_under_the_limit";
    if lumen_common::proc::login_env::var_os(ALONE).is_some() {
        show_enormous_pages();
        return;
    }
    let exe = std::env::current_exe().expect("this program");
    let output = lumen_common::proc::command(exe)
        .args([name, "--exact", "--nocapture"])
        .env(ALONE, "1")
        .output()
        .expect("started");
    let said = String::from_utf8_lossy(&output.stdout);
    let failed = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{said}{failed}");
    assert!(said.contains("1 passed"), "{said}");
}

/// A few KB of file: 500 blank pages, each 5 m wide and high. The whole strip is shown, then
/// pages at the largest zoom, which together are far over the limit.
fn show_enormous_pages() {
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
        // Seven rows at a time, as a wheel does.
        if !(0..7).any(|_| state.pdf_scroll_thumbs(-1.0)) {
            break;
        }
        for _ in 0..6 {
            state.pdf_scroll_thumbs(-1.0);
        }
    }
    assert_eq!(state.pdf_first_thumb(), pages - 7, "the end of the strip");

    for _ in 0..9 {
        state.pdf_zoom_in();
    }
    let mut drawn = 0;
    for page in 1..=12 {
        state.pdf_goto(page);
        wait_for(&mut state, |s| s.pdf_page(page, s.pdf_size()).is_some());
        let shown = state.pdf_page(page, state.pdf_size()).expect("drawn");
        drawn += shown.bitmap.rgba.len() as u64;
        let held = state.code.tools.ext.pdf.picture_bytes();
        assert!(held <= MAX_PICTURE_BYTES, "{held} bytes");
    }
    assert!(drawn > MAX_HELD, "{drawn} bytes do not reach the limit");
    let grown = lumen_common::testutil::peak_memory().saturating_sub(before);
    assert!(grown < MAX_HELD, "grew by {grown} bytes");
}

/// LaTeX builds `doc.pdf` again while it is open.
#[test]
fn a_rebuilt_pdf_shows_its_new_pages_at_the_same_place() {
    let (mut state, dir) = opened("pdf-rebuilt", &make_pdf(9), 9);
    let path = dir.join("workspace").join("doc.pdf");
    state.pdf_goto(6);
    state.pdf_zoom_actual();
    let size = state.pdf_size();
    wait_for(&mut state, |s| s.pdf_page(6, size).is_some());
    let old = state.pdf_page(6, size).expect("drawn").bitmap.width;

    // Gone for a moment, then half written, then whole.
    fs::remove_file(&path).expect("removed");
    assert!(!state.sync_pdf_disk());
    assert_eq!(state.viewer_pdf().expect("pdf").pages, Some(9));
    fs::write(&path, "%PDF-1.7\nhalf").expect("half");
    assert!(state.sync_pdf_disk());
    wait_for(&mut state, |s| {
        s.viewer_pdf().is_some_and(|p| p.error.is_some())
    });
    state.pdf_next();
    fs::write(&path, make_pdf_of(7, 50)).expect("whole");
    assert!(state.sync_pdf_disk());
    wait_for(&mut state, |s| {
        s.viewer_pdf().is_some_and(|p| p.pages == Some(7))
    });
    let shown = state.viewer_pdf().expect("pdf");
    assert_eq!((shown.page, shown.zoom), (6, crate::PdfZoom::Percent(100)));
    let stands_in = state.pdf_page_any(6).expect("no blank page meanwhile");
    assert_eq!(stands_in.bitmap.width, old);
    wait_for(&mut state, |s| s.pdf_page(6, size).is_some());
    let new = state.pdf_page(6, size).expect("drawn").bitmap.width;
    assert_eq!(new, old / 2);
    assert!(!state.sync_pdf_disk(), "nothing changed since");

    // And without being asked, as the viewer follows other files.
    fs::write(&path, make_pdf(8)).expect("again");
    let started = std::time::Instant::now();
    while state.viewer_pdf().expect("pdf").pages != Some(8) {
        assert!(started.elapsed() < lumen_common::testutil::CEILING);
        state.code.tools.disk_checked = None;
        state.poll_editor_disk();
        state.poll_viewer_ext();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// The text of an SVG file counts in the limit: of those not on screen little is kept.
#[test]
fn the_text_of_svg_files_out_of_sight_is_forgotten_and_read_again() {
    let (mut state, dir) = fresh_state("svg-text");
    let work = dir.join("workspace");
    // 27 MB on disk, and 37 MB as lines with their offsets.
    let blank = "          \n".repeat(2_500_000);
    let many = SVG.replace("<rect", &format!("{blank}<rect"));
    fs::write(work.join("a.svg"), &many).expect("a");
    fs::write(work.join("small.svg"), SVG).expect("small");
    let lines = many.lines().count();
    let open = |state: &mut State, path: &str| {
        state.open_file(path);
        wait_for(state, |s| {
            s.preview.viewer.as_ref().is_some_and(|v| v.path == path)
        });
    };
    let peek = |state: &State, path: &str| {
        let view = state.editor_peek(path).expect("stashed");
        view.lines.len()
    };
    open(&mut state, "a.svg");
    open(&mut state, "small.svg");
    assert_eq!(peek(&state, "a.svg"), 0, "too much to keep");
    open(&mut state, "a.svg");
    assert_eq!(peek(&state, "small.svg"), SVG.lines().count(), "kept");
    wait_for(&mut state, |s| {
        s.preview
            .viewer
            .as_ref()
            .is_some_and(|v| v.lines.len() == lines)
    });

    // A file that is gone is not asked for for ever.
    open(&mut state, "small.svg");
    fs::remove_file(work.join("a.svg")).expect("removed");
    open(&mut state, "a.svg");
    wait_for(&mut state, |s| !s.viewer_ext_pending());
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
