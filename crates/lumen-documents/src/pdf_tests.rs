use std::io::Write;

use super::*;

/// A PDF of `objects` (numbered from 1, the first is the catalog) with a correct cross reference
/// table, so nothing depends on the library's repair.
fn file(objects: &[Vec<u8>]) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (at, object) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n", at + 1).bytes());
        out.extend(object);
        out.extend(b"\nendobj\n");
    }
    let table = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).bytes());
    for offset in offsets {
        out.extend(format!("{offset:010} 00000 n \n").bytes());
    }
    out.extend(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{table}\n%%EOF\n",
            objects.len() + 1
        )
        .bytes(),
    );
    out
}

fn stream(dictionary: &str, body: &[u8]) -> Vec<u8> {
    let mut out = format!("<< {dictionary} /Length {} >>\nstream\n", body.len()).into_bytes();
    out.extend(body);
    out.extend(b"\nendstream");
    out
}

/// One page of `media` with `content`, and Helvetica, which the file does not carry.
fn page(media: &str, content: &[u8]) -> Vec<u8> {
    file(&[
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [{media}] /Contents 4 0 R \
             /Resources << /Font << /F1 5 0 R >> >> >>"
        )
        .into_bytes(),
        stream("", content),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
    ])
}

fn deflate(data: &[u8]) -> Vec<u8> {
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
    encoder.write_all(data).expect("compress");
    encoder.finish().expect("compress")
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
    let document = load_pdf(data).expect("opens");
    assert_eq!(
        (document.pages, document.version, document.encrypted),
        (1, "1.7", false)
    );
    let page = document.render(1, 144).expect("drawn");
    assert_eq!(
        (page.bitmap.width, page.bitmap.height, page.dpi),
        (400, 200, 144)
    );
    assert!(dark(&page.bitmap) > 200, "the text shows");
    assert_eq!(document.render(2, 144), Err(Error::Broken));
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
    let page = load_pdf(data)
        .and_then(|document| document.render(1, 72))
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
        let result = load_pdf(data).and_then(|document| document.render(1, 72));
        assert!(result.is_err(), "{:?}", result.map(|page| page.dpi));
    }
    // A file cut anywhere either opens or does not; it never takes the process down.
    for cut in (0..good.len()).step_by(7) {
        let _ = load_pdf(good[..cut].to_vec()).and_then(|document| document.render(1, 72));
    }
}

#[test]
fn an_oversized_page_box_is_drawn_smaller_or_refused() {
    let large = load_pdf(page("0 0 14400 14400", b"0 0 10 10 re f")).expect("opens");
    let drawn = large.render(1, 400).expect("drawn smaller");
    assert!(
        drawn.bitmap.width <= MAX_SIDE && drawn.dpi < 400,
        "{}",
        drawn.dpi
    );
    let endless = load_pdf(page("0 0 100000000 100000000", b"")).expect("opens");
    assert_eq!(endless.render(1, 72), Err(Error::TooLarge));
    let needle = load_pdf(page("0 0 14400 1", b"")).expect("opens");
    assert_eq!(needle.render(1, 72), Err(Error::TooLarge));
}

#[test]
fn deep_nesting_does_not_overflow() {
    let mut nested = b"<< /Type /Catalog /Pages 2 0 R /Deep ".to_vec();
    nested.extend("[".repeat(500_000).bytes());
    nested.extend("]".repeat(500_000).bytes());
    nested.extend(b" >>");
    let _ = load_pdf(file(&[
        nested,
        b"<< /Type /Pages /Kids [] /Count 0 >>".to_vec(),
    ]));
    let saves = "q ".repeat(500_000) + &"[".repeat(500_000);
    let _ =
        load_pdf(page("0 0 200 100", saves.as_bytes())).and_then(|document| document.render(1, 72));
    // A form that draws itself.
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
            b"/X Do /X Do",
        ),
    ]);
    let result = load_pdf(form).and_then(|document| document.render(1, 72));
    assert!(
        matches!(
            result,
            Ok(_) | Err(Error::Timeout | Error::Broken | Error::Busy)
        ),
        "{:?}",
        result.map(|page| page.dpi)
    );
}

#[test]
fn a_compression_bomb_and_an_oversized_picture_are_refused_before_they_unpack() {
    let zeros = vec![0_u8; 200 * 1024 * 1024];
    let once = deflate(&zeros);
    let twice = deflate(&once);
    for (filter, body) in [
        ("/Filter /FlateDecode", once),
        ("/Filter [/FlateDecode /FlateDecode]", twice),
    ] {
        let mut data = page("0 0 200 100", b"");
        data.extend(b"9 0 obj\n");
        data.extend(stream(filter, &body));
        data.extend(b"\nendobj\n");
        assert_eq!(load_pdf(data).map(|_| ()), Err(Error::TooLarge), "{filter}");
    }
    let mut data = page("0 0 200 100", b"");
    data.extend(b"9 0 obj\n");
    data.extend(stream(
        "/Type /XObject /Subtype /Image /Width 100000 /Height 100000",
        b"x",
    ));
    data.extend(b"\nendobj\n");
    assert_eq!(load_pdf(data).map(|_| ()), Err(Error::TooLarge));
    assert_eq!(
        load_pdf(vec![0; MAX_PDF_BYTES + 1]).map(|_| ()),
        Err(Error::TooLarge)
    );
}
