//! An invalid SVG icon is parsed once, not every frame (negative cache).

use crate::svg_icon::RASTERIZE_CALLS;
use lumen_ui::{Color, IconPrimitive, Rect, Scene};
use wgpu::{
    DeviceDescriptor, Extent3d, Instance, InstanceDescriptor, RequestAdapterOptions,
    TextureDescriptor, TextureDimension, TextureFormat, TextureUsages, TextureViewDescriptor,
};

const BROKEN: &str = "<svg viewBox=\"0 0 24 24\"><path d=\"M0 0";
const NOT_SVG: &str = "<html></html>";
const GOOD: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\"><rect width=\"24\" height=\"24\"/></svg>";

fn icon(source: &'static str, side: f32) -> IconPrimitive {
    IconPrimitive::new(
        Rect::new(0.0, 0.0, side, side),
        source,
        Color::rgb(200, 200, 200),
    )
}

#[test]
fn invalid_icons_are_not_reparsed_every_frame() {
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
    let mut scene = Scene::default();
    scene.icons.push(icon(BROKEN, 16.0));
    scene.icons.push(icon(NOT_SVG, 16.0));
    scene.icons.push(icon(GOOD, 16.0));
    // Another size of a known-bad source must not parse again either.
    scene.icons.push(icon(BROKEN, 20.0));

    RASTERIZE_CALLS.with(|calls| calls.set(0));
    for _ in 0..10 {
        renderer
            .render_scene(&device, &queue, &scene, &view, 64, 64)
            .unwrap();
    }
    // First frame: BROKEN once (the 20 px twin is skipped), NOT_SVG once, GOOD once.
    assert_eq!(RASTERIZE_CALLS.with(std::cell::Cell::get), 3);
    assert_eq!(renderer.bad_icon_len(), 2);
    assert_eq!(renderer.icon_cache_len(), 1, "the valid icon still renders");
}

#[test]
fn the_negative_cache_is_bounded() {
    // Distinct broken sources can only be created from static strings; leak a few hundred.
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
    let mut scene = Scene::default();
    for i in 0..600 {
        let source: &'static str = Box::leak(format!("<svg {i}").into_boxed_str());
        scene.icons.push(icon(source, 16.0));
    }
    renderer
        .render_scene(&device, &queue, &scene, &view, 64, 64)
        .unwrap();
    assert!(
        renderer.bad_icon_len() <= 256,
        "{}",
        renderer.bad_icon_len()
    );
}
