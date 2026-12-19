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
fn rect_icon_non_empty() {
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="4" y="4" width="16" height="16" rx="2"/></svg>"#;
    let data = rasterize(svg, 24, 24, Color::rgb(255, 255, 255));
    let Some(data) = data else {
        assert!(false, "rect rasterize returned None");
        return;
    };
    assert_eq!(data.len(), 24 * 24 * 4);
    assert!(any_opaque(&data));
    // Center of an unfilled rect is transparent.
    assert_eq!(pixel(&data, 24, 12, 12), [0, 0, 0, 0]);
    // Top edge stroke is opaque somewhere.
    assert!(pixel(&data, 24, 12, 4)[3] > 0);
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
fn transparent_corners() {
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect x="6" y="6" width="12" height="12" fill="currentColor" stroke="none"/></svg>"#;
    let Some(data) = rasterize(svg, 24, 24, Color::rgba(255, 0, 0, 255)) else {
        assert!(false, "rasterize returned None");
        return;
    };
    assert_eq!(pixel(&data, 24, 0, 0), [0, 0, 0, 0]);
    assert_eq!(pixel(&data, 24, 23, 23), [0, 0, 0, 0]);
    assert_eq!(pixel(&data, 24, 12, 12), [255, 0, 0, 255]);
}

#[test]
fn tinted_pixel_respects_color() {
    let svg = r#"<svg viewBox="0 0 24 24"><rect x="2" y="2" width="20" height="20" fill="currentColor"/></svg>"#;
    let Some(data) = rasterize(svg, 24, 24, Color::rgba(10, 200, 30, 128)) else {
        assert!(false, "rasterize returned None");
        return;
    };
    // Premultiplied RGBA: center pixel has alpha ~128 and color channels premultiplied.
    let center = pixel(&data, 24, 12, 12);
    assert!(
        center[3] >= 127 && center[3] <= 129,
        "alpha was {:?}",
        center
    );
    assert!(
        center[1] > center[0] && center[1] > center[2],
        "pixel {:?}",
        center
    );
    assert!(center[0] <= 10 && center[2] <= 30, "pixel {:?}", center);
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
    let red = pixel(&data, 32, 16, 8);
    assert_eq!(&red[..3], &[255, 0, 0]);
    let blue = pixel(&data, 32, 2, 8);
    assert_eq!(&blue[..3], &[0, 0, 255]);
    let mixed = pixel(&data, 32, 28, 8);
    assert_eq!(&mixed[..3], &[0, 128, 255]);
    assert_eq!(document_dimensions(svg), Some((32, 16)));
    let viewbox_only = r#"<svg viewBox="0 0 24 12"></svg>"#;
    assert_eq!(document_dimensions(viewbox_only), Some((24, 12)));
}
