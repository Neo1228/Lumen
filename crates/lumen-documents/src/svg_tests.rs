use super::*;

const BLACK: [u8; 3] = [0, 0, 0];

fn fonts() {
    crate::set_font_source(lumen_render::document_fonts);
}

fn opened(svg: String, foreground: [u8; 3]) -> Result<SvgDocument, Error> {
    load_svg(svg.into_bytes(), foreground, 100, &Cancel::default()).map(|(document, _)| document)
}

fn draw(svg: &str, width: u32, height: u32) -> Bitmap {
    fonts();
    opened(svg.into(), BLACK)
        .and_then(|document| document.render(width, height, &Cancel::default()))
        .unwrap_or_else(|err| panic!("not drawn: {err:?}"))
}

fn pixel(bitmap: &Bitmap, x: u32, y: u32) -> [u8; 4] {
    let at = (y * bitmap.width + x) as usize * 4;
    bitmap.rgba[at..at + 4].try_into().expect("inside")
}

fn painted(bitmap: &Bitmap) -> usize {
    bitmap.rgba.chunks(4).filter(|p| p[3] > 0).count()
}

#[test]
fn shared_shapes_gradients_clips_and_embedded_pictures_are_drawn() {
    let bitmap = draw(include_str!("testdata/features.svg"), 200, 100);
    assert_eq!((bitmap.width, bitmap.height), (200, 100));
    assert_eq!(pixel(&bitmap, 20, 20), [255, 0, 0, 255], "use of a shape");
    let (left, right) = (pixel(&bitmap, 62, 20), pixel(&bitmap, 97, 20));
    assert!(
        left[2] > left[1] && right[1] > right[2],
        "gradient: {left:?} {right:?}"
    );
    assert_eq!(pixel(&bitmap, 120, 20), [0, 128, 0, 255], "inside the clip");
    assert_eq!(pixel(&bitmap, 145, 20)[3], 0, "outside the clip");
    assert_eq!(pixel(&bitmap, 170, 20), [255, 0, 0, 255], "embedded PNG");
}

/// The app hands the pixels to the graphics card as they come.
#[test]
fn half_transparent_colours_are_premultiplied() {
    let bitmap = draw(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10">
           <rect width="10" height="10" fill="#ff0000" fill-opacity="0.5"/></svg>"##,
        10,
        10,
    );
    assert_eq!(pixel(&bitmap, 5, 5), [128, 0, 0, 128]);
}

#[test]
fn text_is_drawn_in_korean_too() {
    for text in ["Lumen", "\u{d55c}\u{ae00}"] {
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="40">
               <text x="4" y="30" font-size="28">{text}</text></svg>"#
        );
        assert!(painted(&draw(&svg, 120, 40)) > 100, "{text} shows");
    }
}

#[test]
fn current_color_follows_the_foreground_unless_the_document_sets_one() {
    let shape = r#"<rect width="10" height="10" fill="currentColor"/>"#;
    let open = r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10""#;
    let plain = opened(format!("{open}>{shape}</svg>"), [10, 20, 30]);
    let own = opened(
        format!(r##"{open} color="#ff0000">{shape}</svg>"##),
        [10, 20, 30],
    );
    let at = |document: Result<SvgDocument, Error>| {
        pixel(
            &document
                .and_then(|d| d.render(10, 10, &Cancel::default()))
                .expect("drawn"),
            5,
            5,
        )
    };
    assert_eq!(at(plain), [10, 20, 30, 255]);
    assert_eq!(at(own), [255, 0, 0, 255]);
}

#[test]
fn nothing_outside_the_document_is_read() {
    let dir = std::env::temp_dir().join(format!("lumen-svg-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let outside = dir.join("outside.svg");
    std::fs::write(
        &outside,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10"/></svg>"#,
    )
    .expect("outside file");
    let sheet = dir.join("outside.css");
    std::fs::write(&sheet, "rect { fill: #00ff00 }").expect("outside sheet");
    let sheet = sheet.display();
    let path = outside.display();
    let svg = format!(
        r##"<?xml version="1.0"?>
        <!DOCTYPE svg [<!ENTITY secret SYSTEM "file://{path}">]>
        <svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="100" height="10">
        <image href="{path}" width="10" height="10"/>
        <image xlink:href="file://{path}" x="10" width="10" height="10"/>
        <image href="http://127.0.0.1:9/x.png" x="20" width="10" height="10"/>
        <use href="{path}#a" x="30"/>
        <style>@import url("{sheet}"); @import "file://{sheet}";</style>
        <rect width="10" height="10" x="40" fill="none"/>
        <text x="50" y="9" font-size="10">&secret;</text>
        </svg>"##
    );
    let without = draw(&svg.replace("&secret;", ""), 100, 10);
    // The parser may refuse an entity of a file; it must not show what is in it.
    let with = opened(svg, BLACK).and_then(|d| d.render(100, 10, &Cancel::default()));
    std::fs::remove_dir_all(&dir).expect("removed");
    assert_eq!(painted(&without), 0, "every outside reference stays empty");
    assert_eq!(with.map(|bitmap| painted(&bitmap)), Err(Error::Broken));
    // The same rule inside the document does show, so the import above would have.
    let inside = r##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10">
        <style>rect { fill: #00ff00 }</style><rect width="10" height="10" fill="none"/></svg>"##;
    assert_eq!(pixel(&draw(inside, 10, 10), 5, 5), [0, 255, 0, 255]);
}

#[test]
fn what_is_known_to_be_too_large_is_refused_before_it_is_drawn() {
    let open = r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10">"#;
    let deep = format!(
        "{open}{}{}</svg>",
        "<g>".repeat(200_000),
        "</g>".repeat(200_000)
    );
    assert_eq!(opened(deep, BLACK).map(|_| ()), Err(Error::TooLarge));
    let truncated = format!("{open}<rect width=");
    assert_eq!(opened(truncated, BLACK).map(|_| ()), Err(Error::Broken));
    let spaces = " ".repeat(MAX_SVG_BYTES + 1);
    assert_eq!(opened(spaces, BLACK).map(|_| ()), Err(Error::TooLarge));
    let square = r##"<rect width="10" height="10" fill="url(#p)"/>"##;
    let pattern = |size: &str, attributes: &str| {
        format!(
            r#"<pattern id="p" width="{size}" height="{size}" patternUnits="userSpaceOnUse"
               {attributes}><rect width="1" height="1"/></pattern>"#
        )
    };
    let huge = r#"patternTransform="scale(500000000)""#;
    let inside = format!("{open}{}{square}</svg>", pattern("1", huge));
    let inside: String = inside.bytes().map(|b| format!("%{b:02x}")).collect();
    for (what, body) in [
        ("its own size", pattern("100000", "") + square),
        ("its transform", pattern("1", huge) + square),
        (
            "a group around it",
            format!(
                "{}<g transform=\"scale(40000)\">{square}</g>",
                pattern("1", "")
            ),
        ),
        (
            "a document inside",
            format!(r#"<image width="10" height="10" href="data:image/svg+xml,{inside}"/>"#),
        ),
    ] {
        let svg = format!("{open}{body}</svg>");
        assert_eq!(
            opened(svg, BLACK).map(|_| ()),
            Err(Error::TooLarge),
            "{what}"
        );
    }
    // An ordinary pattern is drawn.
    let svg = format!("{open}{}{square}</svg>", pattern("2", ""));
    assert!(painted(&draw(&svg, 10, 10)) > 0);
}

#[test]
fn an_embedded_picture_over_the_pixel_budget_is_refused() {
    // A PNG header that claims 100000 by 100000 pixels; nothing behind it is needed.
    let header = "iVBORw0KGgoAAAANSUhEUgABhqAAAYagCAYAAAAAAAAA";
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10">
        <image width="10" height="10" href="data:image/png;base64,{header}"/></svg>"#
    );
    assert_eq!(opened(svg, BLACK).map(|_| ()), Err(Error::TooLarge));
}
