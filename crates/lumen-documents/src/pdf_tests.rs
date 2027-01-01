use super::*;

#[path = "../tests/files/mod.rs"]
mod files;
#[path = "../tests/page/mod.rs"]
mod one_page;

use files::{file, stream};
use one_page::page;

fn opened(data: Vec<u8>) -> Result<PdfDocument, Error> {
    load_pdf(data, &Cancel::default())
}

fn rendered(document: &PdfDocument, page: usize, dpi: u32) -> Result<PdfPage, Error> {
    let size = PageSize {
        dpi,
        width: MAX_SIDE,
        height: MAX_SIDE,
    };
    document.render(page, size, &Cancel::default())
}

fn dark(bitmap: &Bitmap) -> usize {
    bitmap.rgba.chunks(4).filter(|p| p[0] < 128).count()
}

#[test]
fn a_page_is_drawn_with_text_in_a_font_the_file_does_not_carry() {
    let data = page(
        "0 0 200 100",
        b"BT /F1 24 Tf 10 40 Td (Lumen reads PDF) Tj ET",
    );
    let document = opened(data).expect("opens");
    assert_eq!(
        (document.pages, document.version, document.encrypted),
        (1, "1.7", false)
    );
    let page = rendered(&document, 1, 144).expect("drawn");
    assert_eq!(
        (page.bitmap.width, page.bitmap.height, page.dpi),
        (400, 200, 144)
    );
    assert!(dark(&page.bitmap) > 200, "the text shows");
    assert_eq!(rendered(&document, 2, 144), Err(Error::Broken));
}

#[test]
fn korean_text_in_a_font_the_file_does_not_carry_is_drawn() {
    crate::set_font_source(lumen_render::document_fonts);
    let content = b"BT /F1 32 Tf 10 30 Td <d55cae00> Tj ET";
    let data = file(&[
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 80] /Contents 4 0 R \
          /Resources << /Font << /F1 5 0 R >> >> >>"
            .to_vec(),
        stream("", content),
        b"<< /Type /Font /Subtype /Type0 /BaseFont /HYGoThic-Medium /Encoding /UniKS-UCS2-H \
          /DescendantFonts [6 0 R] >>"
            .to_vec(),
        b"<< /Type /Font /Subtype /CIDFontType0 /BaseFont /HYGoThic-Medium \
          /CIDSystemInfo << /Registry (Adobe) /Ordering (Korea1) /Supplement 1 >> \
          /FontDescriptor 7 0 R >>"
            .to_vec(),
        b"<< /Type /FontDescriptor /FontName /HYGoThic-Medium /Flags 4 >>".to_vec(),
    ]);
    let page = opened(data)
        .and_then(|document| rendered(&document, 1, 72))
        .expect("drawn");
    assert!(dark(&page.bitmap) > 100, "Hangul shows");
}

#[test]
fn damaged_files_are_a_message_not_a_crash() {
    let good = page("0 0 200 100", b"0 0 10 10 re f");
    for data in [
        Vec::new(),
        b"not a PDF".to_vec(),
        good[..20].to_vec(),
        b"%PDF-1.7\n1 0 obj\n<< /Type /Catalog /Pages 1 0 R >>\nendobj\n%%EOF".to_vec(),
    ] {
        let result = opened(data).and_then(|document| rendered(&document, 1, 72));
        assert!(result.is_err(), "{:?}", result.map(|page| page.dpi));
    }
    // A file cut anywhere either opens or does not; it never takes the process down.
    for cut in (0..good.len()).step_by(7) {
        let _ = opened(good[..cut].to_vec()).and_then(|document| rendered(&document, 1, 72));
    }
}

#[test]
fn an_oversized_page_box_is_drawn_smaller_or_refused() {
    let large = opened(page("0 0 14400 14400", b"0 0 10 10 re f")).expect("opens");
    let drawn = rendered(&large, 1, 400).expect("drawn smaller");
    assert!(
        drawn.bitmap.width <= MAX_SIDE && drawn.dpi < 400,
        "{}",
        drawn.dpi
    );
    let endless = opened(page("0 0 100000000 100000000", b"")).expect("opens");
    assert_eq!(rendered(&endless, 1, 72), Err(Error::TooLarge));
    let needle = opened(page("0 0 14400 1", b"")).expect("opens");
    assert_eq!(rendered(&needle, 1, 72), Err(Error::TooLarge));
}

#[test]
fn the_thumbnail_of_a_long_narrow_page_is_a_line() {
    for (media, size) in [("0 0 60 14400", (1, 200)), ("0 0 14400 60", (200, 1))] {
        let document = opened(page(media, b"")).expect("opens");
        let drawn = document.render(1, PageSize::longest(200), &Cancel::default());
        let bitmap = drawn.expect("drawn").bitmap;
        let sides = (bitmap.width, bitmap.height);
        assert!(
            sides == size || sides == (size.0.min(199), size.1.min(199)),
            "{sides:?}"
        );
    }
}

#[test]
fn deep_nesting_does_not_overflow() {
    let mut nested = b"<< /Type /Catalog /Pages 2 0 R /Deep ".to_vec();
    nested.extend("[".repeat(500_000).bytes());
    nested.extend("]".repeat(500_000).bytes());
    nested.extend(b" >>");
    let _ = opened(file(&[
        nested,
        b"<< /Type /Pages /Kids [] /Count 0 >>".to_vec(),
    ]));
    let saves = "q ".repeat(500_000) + &"[".repeat(500_000);
    let _ = opened(page("0 0 200 100", saves.as_bytes()))
        .and_then(|document| rendered(&document, 1, 72));
    // A form that draws itself: the library stops at a depth of its own.
    let form = file(&[
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] /Contents 4 0 R \
          /Resources << /XObject << /X 5 0 R >> >> >>"
            .to_vec(),
        stream("", b"/X Do"),
        stream(
            "/Type /XObject /Subtype /Form /BBox [0 0 100 100] \
             /Resources << /XObject << /X 5 0 R >> >>",
            b"0 0 50 50 re f /X Do",
        ),
    ]);
    let page = opened(form).and_then(|document| rendered(&document, 1, 72));
    assert!(dark(&page.expect("drawn").bitmap) >= 2500);
}

#[test]
fn a_file_over_the_size_limit_is_refused() {
    assert_eq!(
        opened(vec![0; MAX_PDF_BYTES + 1]).map(|_| ()),
        Err(Error::TooLarge)
    );
}
