//! Degenerate sizes, non-finite scene values, readback alignment, bounded caches.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests assert by unwrapping"
)]

use lumen_ui::{
    Color, El, IconPrimitive, Rect, RectPrimitive, Scene, Size, TextPrimitive, build_scene,
};

use crate::error::RenderError;
use crate::headless::{Snapshot, padded_row_bytes, render_headless};
use crate::renderer::icons::{IconQuad, clip_icon_quad};

const SQUARE_ICON: &str =
    r#"<svg viewBox="0 0 24 24"><rect x="2" y="2" width="20" height="20"/></svg>"#;

/// Render, or `None` when the host has no GPU adapter.
fn render(scene: &Scene, width: u32, height: u32) -> Option<Snapshot> {
    match render_headless(scene, width, height) {
        Ok(snapshot) => Some(snapshot),
        Err(RenderError::Adapter(_) | RenderError::Device(_)) => None,
        Err(error) => panic!("render failed: {error}"),
    }
}

fn filled(width: f32, height: f32, color: Color) -> Scene {
    let root = El::column()
        .size(Size::Fixed(width), Size::Fixed(height))
        .fill(color);
    build_scene(&root, width, height)
}

#[test]
fn zero_sized_snapshot_is_an_error() {
    let scene = Scene::default();
    for (w, h) in [(0, 10), (10, 0), (0, 0)] {
        assert!(
            matches!(
                render_headless(&scene, w, h),
                Err(RenderError::InvalidSize { .. })
            ),
            "{w}x{h}"
        );
    }
}

#[test]
fn oversized_snapshot_is_an_error_not_a_wgpu_abort() {
    // 100_000 px exceeds every adapter's max_texture_dimension_2d.
    let scene = Scene::default();
    for (w, h) in [(100_000, 8), (8, 100_000), (u32::MAX, 1)] {
        match render_headless(&scene, w, h) {
            Err(RenderError::InvalidSize { width, height, max }) => {
                assert_eq!((width, height), (w, h));
                assert!(max >= 1);
            }
            Err(RenderError::Adapter(_) | RenderError::Device(_)) => {}
            other => panic!("{w}x{h}: {other:?}"),
        }
    }
}

#[test]
fn padded_rows_are_aligned_and_overflow_is_reported() {
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    for width in [1_u32, 2, 3, 63, 64, 65, 100, 255, 256, 1000] {
        let padded = padded_row_bytes(width).unwrap();
        assert_eq!(padded % align, 0, "width {width}");
        assert!(
            padded >= width * 4 && padded < width * 4 + align,
            "width {width}"
        );
    }
    assert_eq!(padded_row_bytes(u32::MAX), None);
    assert_eq!(padded_row_bytes(u32::MAX / 4 + 1), None);
}

#[test]
fn unaligned_widths_read_back_without_row_skew() {
    let color = Color::rgb(10, 200, 90);
    // Widths that are not a multiple of 64 px force padded rows in the readback.
    for width in [1_u32, 3, 65, 129] {
        let Some(snapshot) = render(&filled(width as f32, 5.0, color), width, 5) else {
            return;
        };
        assert_eq!(snapshot.pixels.len(), width as usize * 5 * 4);
        for (i, px) in snapshot.pixels.as_chunks::<4>().0.iter().enumerate() {
            assert_eq!(*px, [10, 200, 90, 255], "width {width}, pixel {i}");
        }
    }
}

#[test]
fn empty_scene_renders_an_opaque_background() {
    let Some(snapshot) = render(&Scene::default(), 16, 16) else {
        return;
    };
    assert_eq!(snapshot.pixels.len(), 16 * 16 * 4);
    assert!(
        snapshot
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .all(|px| *px == [0, 0, 0, 255])
    );
}

fn rect(rect: Rect) -> RectPrimitive {
    RectPrimitive::new(rect, Color::rgb(255, 0, 0))
        .with_radius(f32::NAN)
        .with_radii([f32::INFINITY, -1.0, f32::NAN, 0.0])
        .with_border(f32::NAN, Color::TRANSPARENT)
        .with_clip(Rect::new(f32::NAN, 0.0, 10.0, 10.0))
}

fn text(size: f32, rect: Rect) -> TextPrimitive {
    TextPrimitive::new(rect, "edge 😀 日本", size, Color::rgb(255, 255, 255))
}

#[test]
fn non_finite_and_degenerate_primitives_render_the_rest_of_the_scene() {
    let mut scene = filled(32.0, 32.0, Color::rgb(0, 0, 255));
    let nan = f32::NAN;
    let inf = f32::INFINITY;
    for r in [
        Rect::new(nan, 0.0, 10.0, 10.0),
        Rect::new(0.0, inf, 10.0, 10.0),
        Rect::new(0.0, 0.0, -5.0, 10.0),
        Rect::new(0.0, 0.0, 0.0, 0.0),
        Rect::new(0.0, 0.0, 10.0, 10.0),
    ] {
        scene.rects.push(rect(r));
    }
    for (size, r) in [
        (nan, Rect::new(0.0, 0.0, 30.0, 10.0)),
        (0.0, Rect::new(0.0, 0.0, 30.0, 10.0)),
        (-4.0, Rect::new(0.0, 0.0, 30.0, 10.0)),
        (12.0, Rect::new(nan, 0.0, 30.0, 10.0)),
        (12.0, Rect::new(0.0, 0.0, inf, 10.0)),
        (12.0, Rect::new(0.0, 0.0, 30.0, 0.0)),
    ] {
        scene.texts.push(text(size, r));
    }
    for r in [
        Rect::new(nan, 0.0, 8.0, 8.0),
        Rect::new(0.0, 0.0, 0.0, 8.0),
        Rect::new(0.0, 0.0, 0.4, 0.4),
        Rect::new(0.0, 0.0, inf, 8.0),
    ] {
        scene
            .icons
            .push(IconPrimitive::new(r, SQUARE_ICON, Color::rgb(0, 255, 0)));
    }
    let Some(snapshot) = render(&scene, 32, 32) else {
        return;
    };
    // The bottom-right pixel is far from every degenerate primitive: still the fill.
    let last = &snapshot.pixels[snapshot.pixels.len() - 4..];
    assert_eq!(last, [0, 0, 255, 255]);
}

#[test]
fn text_of_ten_thousand_clusters_renders() {
    // ZWJ family, flag, combining mark and Hangul syllable clusters repeated.
    let cluster = "👨\u{200d}👩\u{200d}👧🇰🇷e\u{301}한";
    let mut scene = filled(200.0, 40.0, Color::rgb(0, 0, 0));
    let mut long = text(12.0, Rect::new(0.0, 0.0, 200.0, 40.0));
    long.content = cluster.repeat(10_000 / 5);
    scene.texts.push(long);
    let Some(snapshot) = render(&scene, 200, 40) else {
        return;
    };
    let lit = |px: &[u8; 4]| px[..3] != [0, 0, 0];
    assert!(snapshot.pixels.as_chunks::<4>().0.iter().any(lit));
}

#[test]
fn clip_icon_quad_handles_degenerate_and_partial_clips() {
    let rect = Rect::new(10.0, 10.0, 20.0, 20.0);
    let full = clip_icon_quad(rect, None).unwrap();
    assert_eq!(
        full,
        IconQuad {
            rect,
            uv: [0.0, 0.0, 1.0, 1.0]
        }
    );

    // Clip the left half away.
    let half = clip_icon_quad(rect, Some(Rect::new(20.0, 0.0, 100.0, 100.0))).unwrap();
    assert_eq!(half.rect, Rect::new(20.0, 10.0, 10.0, 20.0));
    assert_eq!(half.uv, [0.5, 0.0, 1.0, 1.0]);

    // Fully clipped, empty clip, non-finite inputs, sub-half-pixel icons.
    assert!(clip_icon_quad(rect, Some(Rect::new(100.0, 100.0, 5.0, 5.0))).is_none());
    assert!(clip_icon_quad(rect, Some(Rect::new(10.0, 10.0, 0.0, 5.0))).is_none());
    assert!(clip_icon_quad(rect, Some(Rect::new(f32::NAN, 0.0, 5.0, 5.0))).is_none());
    assert!(clip_icon_quad(Rect::new(f32::NAN, 0.0, 5.0, 5.0), None).is_none());
    assert!(clip_icon_quad(Rect::new(0.0, 0.0, 0.5, 8.0), None).is_none());
    assert!(clip_icon_quad(Rect::new(0.0, 0.0, f32::INFINITY, 8.0), None).is_none());
}

#[test]
fn icon_cache_stays_bounded_across_frames() {
    use wgpu::{
        DeviceDescriptor, Extent3d, Instance, InstanceDescriptor, TextureDescriptor,
        TextureDimension, TextureFormat, TextureUsages, TextureViewDescriptor,
    };
    let instance = Instance::new(InstanceDescriptor::new_without_display_handle());
    let Ok(adapter) =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
    else {
        return;
    };
    let Ok((device, queue)) =
        pollster::block_on(adapter.request_device(&DeviceDescriptor::default()))
    else {
        return;
    };
    let format = TextureFormat::Rgba8Unorm;
    let texture = device.create_texture(&TextureDescriptor {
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
    let view = texture.create_view(&TextureViewDescriptor::default());
    let mut renderer = crate::Renderer::new(&device, &queue, format).unwrap();
    // 40 frames x 40 never-repeating icon sizes: 1,600 distinct textures requested.
    for frame in 0..40_u32 {
        let mut scene = Scene::default();
        for i in 0..40_u32 {
            let side = 4.0 + (frame * 40 + i) as f32 * 0.01;
            scene.icons.push(IconPrimitive::new(
                Rect::new(0.0, 0.0, side, side),
                SQUARE_ICON,
                Color::rgb((frame * 6) as u8, i as u8, 7),
            ));
        }
        renderer
            .render_scene(&device, &queue, &scene, &view, 64, 64)
            .unwrap();
        assert!(
            renderer.icon_cache_len() <= 512 + 40,
            "frame {frame}: {} cached icon textures",
            renderer.icon_cache_len()
        );
    }
}

#[test]
fn oversized_target_is_rejected_by_the_renderer() {
    use wgpu::{
        DeviceDescriptor, Instance, InstanceDescriptor, RequestAdapterOptions, TextureFormat,
    };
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
    let max = device.limits().max_texture_dimension_2d;
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let mut renderer = crate::Renderer::new(&device, &queue, TextureFormat::Rgba8Unorm).unwrap();
    let result = renderer.render_scene(&device, &queue, &Scene::default(), &view, max + 1, 4);
    assert!(
        matches!(result, Err(RenderError::InvalidSize { .. })),
        "{result:?}"
    );
    // A zero-sized frame (minimised window) stays a no-op.
    renderer
        .render_scene(&device, &queue, &Scene::default(), &view, 0, 4)
        .unwrap();
}
