use super::*;

const BLACK: [u8; 3] = [0, 0, 0];

fn fonts() {
    crate::set_font_source(lumen_render::document_fonts);
}

fn draw(svg: &str, width: u32, height: u32) -> Bitmap {
    fonts();
    load_svg(svg.as_bytes().to_vec(), BLACK)
        .and_then(|document| document.render(width, height))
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
    let plain = load_svg(format!("{open}>{shape}</svg>").into_bytes(), [10, 20, 30]);
    let own = load_svg(
        format!(r##"{open} color="#ff0000">{shape}</svg>"##).into_bytes(),
        [10, 20, 30],
    );
    let at = |document: Result<SvgDocument, Error>| {
        pixel(
            &document.and_then(|d| d.render(10, 10)).expect("drawn"),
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
    let path = outside.display();
    let svg = format!(
        r##"<?xml version="1.0"?>
        <!DOCTYPE svg [<!ENTITY secret SYSTEM "file://{path}">]>
        <svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="40" height="10">
        <image href="{path}" width="10" height="10"/>
        <image xlink:href="file://{path}" x="10" width="10" height="10"/>
        <image href="http://127.0.0.1:9/x.png" x="20" width="10" height="10"/>
        <use href="{path}#a" x="30"/>
        <style>@import url("{path}");</style>
        </svg>"##
    );
    let bitmap = draw(&svg, 40, 10);
    std::fs::remove_dir_all(&dir).expect("removed");
    assert_eq!(painted(&bitmap), 0, "every outside reference stays empty");
}

#[test]
fn hostile_documents_are_refused_not_drawn() {
    let open = r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10">"#;
    let refused = |svg: String| load_svg(svg.into_bytes(), BLACK).and_then(|d| d.render(10, 10));
    let deep = format!(
        "{open}{}{}</svg>",
        "<g>".repeat(200_000),
        "</g>".repeat(200_000)
    );
    assert_eq!(refused(deep), Err(Error::TooLarge));
    let truncated = format!("{open}<rect width=");
    assert_eq!(refused(truncated), Err(Error::Broken));
    let mut expanding = format!(r#"{open}<defs><rect id="a0" width="1" height="1"/>"#);
    for level in 1..12 {
        let uses = format!(r##"<use href="#a{}"/>"##, level - 1).repeat(10);
        expanding.push_str(&format!(r#"<g id="a{level}">{uses}</g>"#));
    }
    expanding.push_str(r##"</defs><use href="#a11"/></svg>"##);
    let result = refused(expanding);
    assert!(
        matches!(result, Err(Error::TooLarge | Error::Timeout | Error::Busy)),
        "{:?}",
        result.map(|_| ())
    );
    let tile = format!(
        r##"{open}<pattern id="p" width="100000" height="100000" patternUnits="userSpaceOnUse"><rect width="5" height="5"/></pattern><rect width="10" height="10" fill="url(#p)"/></svg>"##
    );
    assert_eq!(refused(tile), Err(Error::TooLarge));
    assert_eq!(
        load_svg(vec![b' '; MAX_BYTES + 1], BLACK).map(|_| ()),
        Err(Error::TooLarge)
    );
}

#[test]
fn an_embedded_picture_over_the_pixel_budget_is_refused() {
    // A PNG header that claims 100000 by 100000 pixels; nothing behind it is needed.
    let header = "iVBORw0KGgoAAAANSUhEUgABhqAAAYagCAYAAAAAAAAA";
    let svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10">
        <image width="10" height="10" href="data:image/png;base64,{header}"/></svg>"#
    );
    assert_eq!(
        load_svg(svg.into_bytes(), BLACK).map(|_| ()),
        Err(Error::TooLarge)
    );
}
