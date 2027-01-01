//! Large files that are not hostile, against a real helper process: no limit on a whole document
//! stops a page that the helper can draw.

#![allow(clippy::expect_used, reason = "test assertions and fixtures")]

use lumen_documents::{
    Bitmap, Cancel, Error, MAX_SIDE, PageSize, font_questions, load_pdf, load_svg,
    use_helper_for_tests,
};

mod files;

fn dpi(dpi: u32) -> PageSize {
    PageSize {
        dpi,
        width: MAX_SIDE,
        height: MAX_SIDE,
    }
}

mod packed;

use packed::{deflate, pictures};

fn start() {
    use_helper_for_tests(env!("CARGO_BIN_EXE_lumen-document-helper").into());
    lumen_documents::set_font_source(lumen_render::document_fonts);
}

fn dark(bitmap: &Bitmap) -> usize {
    bitmap.rgba.chunks(4).filter(|p| p[0] < 128).count()
}

/// Lines of `row` bytes, every fourth part of the height dark.
fn banded(row: usize, height: usize) -> Vec<u8> {
    let mut data = vec![0xff; row * height];
    for (at, line) in data.chunks_mut(row).enumerate() {
        if (at * 8 / height).is_multiple_of(2) {
            line.fill(0);
        }
        // Not one run of equal bytes from end to end.
        line[at % row] = at as u8;
    }
    data
}

/// Draw `pages` of a document of `count` pages that each hold the same picture.
fn every_page_draws(dictionary: &str, packed: &[u8], count: usize, pages: &[usize]) {
    start();
    let all = vec![(dictionary.to_owned(), packed); count];
    let cancel = Cancel::default();
    let document = load_pdf(pictures(&all), &cancel).expect("opens");
    assert_eq!(document.pages, count);
    for page in pages {
        let drawn = document.render(*page, dpi(144), &cancel).expect("drawn");
        let dark = dark(&drawn.bitmap);
        let all = drawn.bitmap.rgba.len() / 4;
        assert!((all / 3..all * 2 / 3).contains(&dark), "{dark} of {all}");
    }
}

/// 40 pages of A4 in colour at 300 dpi: 1 GB of pictures, 26 MB on each page.
#[test]
fn a_book_of_scans_draws_page_by_page() {
    let packed = deflate(&banded(2480 * 3, 3508));
    every_page_draws(
        "/Width 2480 /Height 3508 /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode",
        &packed,
        40,
        &[1, 40],
    );
}

/// 69.7 million pixels.
#[test]
fn an_a3_page_at_600_dpi_in_black_and_white_draws() {
    let packed = deflate(&banded(7016_usize.div_ceil(8), 9933));
    every_page_draws(
        "/Width 7016 /Height 9933 /ColorSpace /DeviceGray /BitsPerComponent 1 \
         /Filter /FlateDecode",
        &packed,
        1,
        &[1],
    );
}

#[test]
fn a_deck_of_screenshots_draws_slide_by_slide() {
    let packed = deflate(&banded(1920 * 3, 1080));
    every_page_draws(
        "/Width 1920 /Height 1080 /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode",
        &packed,
        150,
        &[1, 75, 150],
    );
}

#[test]
fn a_page_that_cannot_be_drawn_fails_alone() {
    start();
    let good = deflate(&banded(64, 64));
    let plain = "/Width 64 /Height 64 /ColorSpace /DeviceGray /BitsPerComponent 8 \
                 /Filter /FlateDecode";
    let fax = "/Width 1 /Height 40000000 /ColorSpace /DeviceGray /BitsPerComponent 1 \
               /Filter /CCITTFaxDecode /DecodeParms << /K -1 /Columns 2000000000 >>";
    let document = pictures(&[
        (plain.to_owned(), &good),
        (fax.to_owned(), b"\x00\x10\x01\x00\x10\x01"),
        (plain.to_owned(), &good),
    ]);
    let cancel = Cancel::default();
    let document = load_pdf(document, &cancel).expect("opens");
    let draw = |page| document.render(page, dpi(72), &cancel).map(|_| ());
    assert_eq!(
        [draw(1), draw(2), draw(3)],
        [Ok(()), Err(Error::Memory), Ok(())]
    );
}

fn labels(count: usize, text: impl Fn(usize) -> String) -> Vec<u8> {
    let labels: String = (0..count)
        .map(|at| {
            let (x, y) = (at % 100 * 20, at / 100 * 10 + 10);
            format!(r#"<text x="{x}" y="{y}" font-size="8">{}</text>"#, text(at))
        })
        .collect();
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="2000" height="2000">{labels}</svg>"#)
        .into_bytes()
}

#[test]
fn a_diagram_of_twenty_thousand_labels_is_drawn() {
    start();
    let data = labels(20_000, |at| format!("n{at}"));
    let (_, bitmap) = load_svg(data, [0; 3], 1000, &Cancel::default()).expect("drawn");
    let painted = bitmap.rgba.chunks(4).filter(|p| p[3] > 0).count();
    assert!(painted > 50_000, "{painted}");
}

/// Each letter is missing from every installed face, which the app finds out once for each.
#[test]
fn labels_in_a_script_without_a_font_do_not_stop_the_drawing() {
    start();
    let data = labels(5000, |at| {
        // Letters of the private use plane 16, which no face here has.
        let letter = char::from_u32(0x10_0000 + (at % 40) as u32).unwrap_or('?');
        format!("{letter}{letter}a")
    });
    let (_, bitmap) = load_svg(data, [0; 3], 1000, &Cancel::default()).expect("drawn");
    let painted = bitmap.rgba.chunks(4).filter(|p| p[3] > 0).count();
    assert!(painted > 5000, "{painted}");
    // 40 letters in 5000 labels: each is asked about a few times, not once for each label.
    assert!(font_questions() < 1000, "{} questions", font_questions());
}
