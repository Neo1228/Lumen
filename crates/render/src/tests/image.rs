//! PNG decoding, drawing through the icon pipeline, and the texture cache budget.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests assert by unwrapping"
)]

use lumen_ui::{Color, El, Image, Rect, Scene, Size, build_scene};
use wgpu::{
    DeviceDescriptor, Extent3d, Instance, InstanceDescriptor, RequestAdapterOptions,
    TextureDescriptor, TextureDimension, TextureFormat, TextureUsages, TextureViewDescriptor,
};

use crate::{RenderError, decode_png, render_headless};

fn png(
    width: u32,
    height: u32,
    color: png::ColorType,
    depth: png::BitDepth,
    data: &[u8],
) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(color);
    encoder.set_depth(depth);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(data).unwrap();
    writer.finish().unwrap();
    out
}

#[test]
fn decodes_every_png_flavour_to_rgba() {
    let rgba = png(
        1,
        2,
        png::ColorType::Rgba,
        png::BitDepth::Eight,
        &[1, 2, 3, 4, 5, 6, 7, 8],
    );
    assert_eq!(decode_png(&rgba).unwrap().rgba(), [1, 2, 3, 4, 5, 6, 7, 8]);
    let rgb = png(1, 1, png::ColorType::Rgb, png::BitDepth::Eight, &[9, 8, 7]);
    assert_eq!(decode_png(&rgb).unwrap().rgba(), [9, 8, 7, 255]);
    let gray = png(
        2,
        1,
        png::ColorType::Grayscale,
        png::BitDepth::Eight,
        &[10, 200],
    );
    assert_eq!(
        decode_png(&gray).unwrap().rgba(),
        [10, 10, 10, 255, 200, 200, 200, 255]
    );
    let gray_alpha = png(
        1,
        1,
        png::ColorType::GrayscaleAlpha,
        png::BitDepth::Eight,
        &[50, 128],
    );
    assert_eq!(decode_png(&gray_alpha).unwrap().rgba(), [50, 50, 50, 128]);
    let deep = png(
        1,
        1,
        png::ColorType::Rgb,
        png::BitDepth::Sixteen,
        &[0xff, 0xff, 0x80, 0x00, 0x00, 0x00],
    );
    assert_eq!(
        decode_png(&deep).unwrap().rgba(),
        [255, 128, 0, 255],
        "16 bit is reduced to 8"
    );
}

#[test]
fn palette_png_with_transparency_is_expanded() {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, 2, 1);
    encoder.set_color(png::ColorType::Indexed);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_palette(vec![255, 0, 0, 0, 0, 255]);
    encoder.set_trns(vec![255, 64]);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&[0, 1]).unwrap();
    writer.finish().unwrap();
    assert_eq!(
        decode_png(&out).unwrap().rgba(),
        [255, 0, 0, 255, 0, 0, 255, 64]
    );
}

#[test]
fn garbage_and_oversized_headers_are_errors_not_panics() {
    assert!(matches!(
        decode_png(b"not a png"),
        Err(RenderError::ImageDecode(_))
    ));
    assert!(decode_png(&[]).is_err());
    let valid = png(
        1,
        1,
        png::ColorType::Rgba,
        png::BitDepth::Eight,
        &[1, 2, 3, 4],
    );
    assert!(
        decode_png(&valid[..valid.len() - 8]).is_err(),
        "truncated data"
    );
    // A header claiming 20000 x 20000 is refused before any pixel buffer exists.
    let mut huge = png(1, 1, png::ColorType::Rgba, png::BitDepth::Eight, &[0; 4]);
    huge[16..20].copy_from_slice(&20_000_u32.to_be_bytes());
    huge[20..24].copy_from_slice(&20_000_u32.to_be_bytes());
    // The IHDR checksum no longer matches; either failure is a clean error.
    assert!(decode_png(&huge).is_err());
}

fn quadrants() -> std::sync::Arc<Image> {
    // red green / blue half-transparent white
    let pixels = [
        255, 0, 0, 255, 0, 255, 0, 255, //
        0, 0, 255, 255, 255, 255, 255, 128,
    ];
    Image::new(2, 2, pixels.to_vec()).unwrap()
}

#[test]
fn an_image_is_scaled_into_its_box_and_blended() {
    let root = El::column()
        .size(Size::Fixed(40.0), Size::Fixed(40.0))
        .fill(Color::rgb(0, 0, 0))
        .child(El::image(quadrants()).size_px(40.0, 40.0));
    let scene = build_scene(&root, 40.0, 40.0);
    assert_eq!(scene.images.len(), 1);
    let Ok(snap) = render_headless(&scene, 40, 40) else {
        return;
    };
    let at = |x: u32, y: u32| {
        let i = ((y * 40 + x) * 4) as usize;
        [snap.pixels[i], snap.pixels[i + 1], snap.pixels[i + 2]]
    };
    assert_eq!(at(5, 5), [255, 0, 0], "top-left red");
    assert_eq!(at(35, 5), [0, 255, 0], "top-right green");
    assert_eq!(at(5, 35), [0, 0, 255], "bottom-left blue");
    let blended = at(35, 35);
    assert!(
        (125..=131).contains(&blended[0]) && blended[0] == blended[1],
        "half white over black: {blended:?}"
    );
}

#[test]
fn an_image_clipped_by_its_parent_is_cut() {
    let root = El::column()
        .size(Size::Fixed(40.0), Size::Fixed(40.0))
        .fill(Color::rgb(0, 0, 0))
        .child(
            El::row()
                .size_px(20.0, 40.0)
                .clip()
                .child(El::image(quadrants()).size_px(40.0, 40.0)),
        );
    let scene = build_scene(&root, 40.0, 40.0);
    let Ok(snap) = render_headless(&scene, 40, 40) else {
        return;
    };
    let px = |x: u32, y: u32| snap.pixels[((y * 40 + x) * 4) as usize + 1];
    assert_eq!(px(5, 5), 0, "red has no green");
    assert_eq!(px(30, 5), 0, "the green quadrant is clipped away");
}

#[test]
fn the_texture_cache_counts_uploads_and_sheds_unused_images_over_budget() {
    let instance = Instance::new(InstanceDescriptor::new_without_display_handle());
    let Ok(adapter) =
        pollster::block_on(instance.request_adapter(&RequestAdapterOptions::default()))
    else {
        return;
    };
    let Ok((device, queue)) =
        pollster::block_on(adapter.request_device(&DeviceDescriptor::default()))
    else {
        return;
    };
    let format = TextureFormat::Rgba8Unorm;
    let target = device.create_texture(&TextureDescriptor {
        label: None,
        size: Extent3d {
            width: 64,
            height: 64,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format,
        usage: TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = target.create_view(&TextureViewDescriptor::default());
    let mut renderer = crate::Renderer::new(&device, &queue, format).unwrap();
    let scene_of = |image: std::sync::Arc<Image>| {
        let mut scene = Scene::default();
        scene.images.push(lumen_ui::ImagePrimitive::new(
            Rect::new(0.0, 0.0, 32.0, 32.0),
            image,
        ));
        scene
    };
    let first = scene_of(quadrants());
    for _ in 0..5 {
        renderer
            .render_scene(&device, &queue, &first, &view, 64, 64)
            .unwrap();
    }
    let stats = renderer.stats();
    assert_eq!(
        (stats.textures, stats.uploads, stats.evictions),
        (1, 1, 0),
        "one upload for five frames"
    );
    assert_eq!(stats.bytes, 2 * 2 * 4);

    // Distinct large images pile up unused textures past the byte budget; the
    // one in use survives and the rest are shed.
    let side = 2048_u32;
    for shade in 0..14_u8 {
        let big = Image::new(side, side, vec![shade; (side * side * 4) as usize]).unwrap();
        renderer
            .render_scene(&device, &queue, &scene_of(big), &view, 64, 64)
            .unwrap();
    }
    let stats = renderer.stats();
    assert!(stats.evictions > 0, "{stats:?}");
    assert!(
        stats.bytes <= crate::renderer::icons::TEXTURE_BYTE_BUDGET + u64::from(side * side * 4),
        "{stats:?}"
    );
    assert!(stats.textures >= 1);
}
