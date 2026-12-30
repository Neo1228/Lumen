#![allow(
    clippy::assertions_on_constants,
    clippy::manual_is_multiple_of,
    reason = "tests pin constants and bit tricks literally"
)]

use super::*;

fn pixel(data: &[u8], w: u32, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * w + x) * 4) as usize;
    [data[i], data[i + 1], data[i + 2], data[i + 3]]
}

fn any_opaque(data: &[u8]) -> bool {
    data.iter().skip(3).step_by(4).any(|a| *a > 0)
}

#[test]
fn path_arc_and_bezier_non_empty() {
    let svg = r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 2a10 10 0 1 0 0 20 10 10 0 1 0 0-20z"/><path d="M8 12 C8 8 16 8 16 12 S8 16 8 12"/><path d="M5 5 Q12 2 19 5 T19 19"/><line x1="2" y1="22" x2="22" y2="22"/><polyline points="2,12 4,10 6,12"/><polygon points="18,18 20,18 19,20"/><circle cx="12" cy="12" r="2"/><ellipse cx="17" cy="7" rx="2" ry="1"/></svg>"#;
    let data = rasterize(svg, 48, 48, Color::rgb(255, 0, 0));
    let Some(data) = data else {
        assert!(false, "path rasterize returned None");
        return;
    };
    assert_eq!(data.len(), 48 * 48 * 4);
    assert!(any_opaque(&data));
}

#[test]
fn invalid_svg_returns_none() {
    assert!(rasterize("<svg", 24, 24, Color::rgb(255, 255, 255)).is_none());
    assert!(rasterize("not xml at all", 24, 24, Color::rgb(255, 255, 255)).is_none());
    assert!(rasterize("<div/>", 24, 24, Color::rgb(255, 255, 255)).is_none());
    assert!(
        rasterize(
            "<svg viewBox=\"0 0 24 24\"/>",
            0,
            24,
            Color::rgb(255, 255, 255)
        )
        .is_none()
    );
    assert!(
        rasterize(
            "<svg viewBox=\"0 0 24 24\"/>",
            24,
            0,
            Color::rgb(255, 255, 255)
        )
        .is_none()
    );
    assert!(
        rasterize(
            "<svg viewBox=\"0 0 24 24\"/>",
            2000,
            24,
            Color::rgb(255, 255, 255)
        )
        .is_none()
    );
}

#[test]
fn group_inheritance_and_viewbox_scaling() {
    let svg = r#"<svg viewBox="2 2 20 20"><g fill="none" stroke="currentColor" stroke-width="4" stroke-linecap="square"><g opacity="0.5"><rect x="4" y="4" width="16" height="16"/></g></g></svg>"#;
    let Some(data) = rasterize(svg, 40, 40, Color::rgb(0, 128, 255)) else {
        assert!(false, "rasterize returned None");
        return;
    };
    assert!(any_opaque(&data));
    // Find any pixel with partial alpha (group opacity 0.5).
    assert!(data.iter().skip(3).step_by(4).any(|a| *a > 100 && *a < 150));
}

#[test]
fn colored_viewer_raster_keeps_fill_colours_and_reports_dimensions() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="16" viewBox="0 0 16 8"><rect x="0" y="0" width="16" height="8" fill="#ff0000"/><rect x="8" y="0" width="8" height="8" fill="rgb(0,128,255)"/><rect x="0" y="0" width="4" height="8" fill="blue"/></svg>"##;
    let data = rasterize_colored(svg, 32, 16, Color::rgb(0, 0, 0)).expect("raster");
    let red = pixel(&data, 32, 12, 8);
    assert_eq!(&red[..3], &[255, 0, 0]);
    let blue = pixel(&data, 32, 2, 8);
    assert_eq!(&blue[..3], &[0, 0, 255]);
    let mixed = pixel(&data, 32, 28, 8);
    assert_eq!(&mixed[..3], &[0, 128, 255]);
    assert_eq!(document_dimensions(svg), Some((32, 16)));
    let viewbox_only = r#"<svg viewBox="0 0 24 12"></svg>"#;
    assert_eq!(document_dimensions(viewbox_only), Some((24, 12)));
}

#[test]
fn dashed_circle_respects_dasharray_and_user_space_rotation() {
    let svg = r#"<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="2"><circle cx="8" cy="8" r="7" stroke-dasharray="22 44" transform="rotate(-90 8 8)"/></svg>"#;
    let pixels = rasterize(svg, 16, 16, Color::rgb(255, 255, 255)).expect("raster");
    let alpha = |x: usize, y: usize| pixels[(y * 16 + x) * 4 + 3];
    assert!(alpha(8, 1) > 100, "arc covers the top after rotate(-90)");
    assert!(alpha(8, 14) < 80, "opposite side is in the dash gap");
}

#[test]
fn gradient_paints_resolve_instead_of_falling_back_to_black() {
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="0"><stop offset="0" stop-color="#FFFFFF"/><stop offset="1" stop-color="#0000FF"/></linearGradient></defs><rect width="64" height="64" fill="url(#g)"/></svg>"##;
    let pixels = rasterize_colored(svg, 64, 64, Color::rgb(0, 0, 0)).expect("the svg rasterizes");
    let at = |x: usize, y: usize| &pixels[(y * 64 + x) * 4..][..4];
    assert!(at(32, 32)[2] > 30, "centre is black: {:?}", at(32, 32));
    assert!(
        at(2, 32)[0] > 200,
        "gradient start is not light: {:?}",
        at(2, 32)
    );
}

#[test]
fn an_off_centre_glyph_is_centred_on_whole_pixels_and_keeps_its_size() {
    let svg = r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M2 2h8v8h-8z"/></svg>"#;
    let Some(ink) = icon_ink(svg) else {
        assert!(false, "no ink");
        return;
    };
    let placement = ink.placement(48.0, 48.0);
    assert_eq!(
        (placement.scale, placement.dx, placement.dy),
        (1.0, 12.0, 12.0)
    );
}

#[test]
fn ink_past_the_view_box_shrinks_to_fit_and_marked_glyphs_stay() {
    let svg = r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="4"><path d="M0 12h24"/><path d="M12 0v24"/></svg>"#;
    let big = icon_ink(svg).map(|ink| ink.placement(24.0, 24.0));
    assert!(big.is_some_and(|p| p.scale <= 1.0));
    let data = rasterize_icon(
        r#"<svg viewBox="0 0 24 24"><rect width="24" height="24" fill="currentColor"/></svg>"#,
        32,
        32,
        Color::rgb(255, 255, 255),
        Placement {
            scale: 0.75,
            dx: 0.0,
            dy: 0.0,
        },
    );
    let Some(data) = data else {
        assert!(false, "rasterize failed");
        return;
    };
    assert_eq!(pixel(&data, 32, 1, 16)[3], 0);
    assert_eq!(pixel(&data, 32, 16, 16)[3], 255);

    let marked = r#"<svg data-optical="" viewBox="0 0 24 24" stroke="currentColor"><path d="M2 2h8"/></svg>"#;
    assert!(icon_ink(marked).is_some_and(|ink| ink.placement(48.0, 48.0) == Placement::AUTHORED));
}
