//! Long-run renderer caches stay bounded: the shaped-text cache only holds the
//! texts of the current frame (old buffers are retained by generation), and
//! steady frames churn glyph uploads without growing it.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "tests assert by unwrapping"
)]

use lumen_ui::{Color, Rect, RectPrimitive, Scene, TextPrimitive};
use wgpu::{
    DeviceDescriptor, Extent3d, Instance, InstanceDescriptor, TextureDescriptor, TextureDimension,
    TextureFormat, TextureUsages, TextureViewDescriptor,
};

fn text(content: String) -> TextPrimitive {
    TextPrimitive::new(
        Rect::new(0.0, 0.0, 200.0, 18.0),
        content,
        13.0,
        Color::rgb(220, 220, 220),
    )
}

#[test]
fn shaped_text_cache_holds_only_the_current_frame_over_a_long_run() {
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
            width: 256,
            height: 256,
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
    const TEXTS: usize = 12;
    const FRAMES: u32 = 600; // 10 s of 60 fps frames, every text new each frame
    for frame in 0..FRAMES {
        let mut scene = Scene::default();
        for i in 0..TEXTS {
            scene
                .texts
                .push(text(format!("frame {frame} text {i} shaping")));
        }
        renderer
            .render_scene(&device, &queue, &scene, &view, 256, 256)
            .unwrap();
        assert!(
            renderer.text_cache_len() <= TEXTS,
            "frame {frame}: {} cached shaped texts",
            renderer.text_cache_len()
        );
    }
    // A steady frame keeps the same entries (full hit rate, no growth).
    let mut steady = Scene::default();
    for i in 0..TEXTS {
        steady.texts.push(text(format!("steady line {i}")));
    }
    renderer
        .render_scene(&device, &queue, &steady, &view, 256, 256)
        .unwrap();
    assert_eq!(renderer.text_cache_len(), TEXTS);
    renderer
        .render_scene(&device, &queue, &steady, &view, 256, 256)
        .unwrap();
    assert_eq!(renderer.text_cache_len(), TEXTS);
}

#[test]
fn plain_frames_and_resizes_do_not_allocate_offscreen_targets() {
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
    let make_view = |w: u32, h: u32| {
        let texture = device.create_texture(&TextureDescriptor {
            label: None,
            size: Extent3d {
                width: w,
                height: h,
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
        (texture, view)
    };
    let (_t1, v1) = make_view(64, 64);
    let (_t2, v2) = make_view(96, 80);
    let mut renderer = crate::Renderer::new(&device, &queue, format).unwrap();
    let mut plain = Scene::default();
    plain.rects.push(RectPrimitive::new(
        Rect::new(0.0, 0.0, 10.0, 10.0),
        Color::rgba(255, 0, 0, 255),
    ));
    renderer
        .render_scene(&device, &queue, &plain, &v1, 64, 64)
        .unwrap();
    assert_eq!(
        renderer.target_size(),
        None,
        "plain scene needs no blur targets"
    );
    // A resize of a plain scene still allocates none.
    renderer
        .render_scene(&device, &queue, &plain, &v2, 96, 80)
        .unwrap();
    assert_eq!(renderer.target_size(), None);
    // Glass needs them, at the current size.
    let mut glass = Scene::default();
    glass.rects.push(
        RectPrimitive::new(Rect::new(0.0, 0.0, 10.0, 10.0), Color::rgba(255, 0, 0, 64))
            .with_glass(true),
    );
    renderer
        .render_scene(&device, &queue, &glass, &v2, 96, 80)
        .unwrap();
    assert_eq!(renderer.target_size(), Some((96, 80)));
    // Back to plain frames at another size: the old targets stay untouched.
    renderer
        .render_scene(&device, &queue, &plain, &v1, 64, 64)
        .unwrap();
    assert_eq!(renderer.target_size(), Some((96, 80)));
}

const GOOD_ICON: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\"><rect width=\"24\" height=\"24\"/></svg>";

fn low_limit_device() -> Option<(wgpu::Device, wgpu::Queue)> {
    let instance = Instance::new(InstanceDescriptor::new_without_display_handle());
    let adapter =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            .ok()?;
    let limits = wgpu::Limits {
        max_texture_dimension_2d: 256,
        ..wgpu::Limits::default()
    };
    pollster::block_on(adapter.request_device(&DeviceDescriptor {
        required_limits: limits,
        ..DeviceDescriptor::default()
    }))
    .ok()
}

#[test]
fn ten_thousand_distinct_texts_never_accumulate_in_the_text_cache() {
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
            width: 256,
            height: 256,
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
    const PER_FRAME: usize = 500;
    const FRAMES: usize = 20; // 10,000 distinct texts
    for frame in 0..FRAMES {
        let mut scene = Scene::default();
        for i in 0..PER_FRAME {
            scene
                .texts
                .push(text(format!("distinct line {frame}:{i} shaped")));
        }
        renderer
            .render_scene(&device, &queue, &scene, &view, 256, 256)
            .unwrap();
        assert!(
            renderer.text_cache_len() <= PER_FRAME,
            "frame {frame}: {} shaped texts cached",
            renderer.text_cache_len()
        );
    }
    // The last frame's texts stay cached when reused; nothing older does.
    let mut steady = Scene::default();
    for i in 0..PER_FRAME {
        steady
            .texts
            .push(text(format!("distinct line {}:{i} shaped", FRAMES - 1)));
    }
    renderer
        .render_scene(&device, &queue, &steady, &view, 256, 256)
        .unwrap();
    assert_eq!(renderer.text_cache_len(), PER_FRAME);
}

#[test]
fn window_size_churn_keeps_targets_and_icon_textures_bounded() {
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
    let mut renderer = crate::Renderer::new(&device, &queue, format).unwrap();
    let mut last = (0, 0);
    for i in 0..140u32 {
        // 140 window sizes, each frame with glass (re-creating targets) and four
        // distinct tinted icons (churning the texture cache).
        let (w, h) = (64 + (i % 19), 64 + ((i * 5) % 17));
        last = (w, h);
        let texture = device.create_texture(&TextureDescriptor {
            label: None,
            size: Extent3d {
                width: w,
                height: h,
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
        let mut scene = Scene::default();
        scene.rects.push(
            RectPrimitive::new(Rect::new(0.0, 0.0, 20.0, 20.0), Color::rgba(255, 0, 0, 64))
                .with_glass(true),
        );
        for j in 0..4u8 {
            scene.icons.push(lumen_ui::IconPrimitive::new(
                Rect::new(0.0, 0.0, 16.0, 16.0),
                GOOD_ICON,
                Color::rgba(i as u8, 80 + j * 40, 120, 255),
            ));
        }
        renderer
            .render_scene(&device, &queue, &scene, &view, w, h)
            .unwrap();
        assert_eq!(renderer.target_size(), Some((w, h)));
        let stats = renderer.stats();
        assert!(
            stats.textures <= crate::renderer::icons::ICON_CACHE_LIMIT + 4,
            "frame {i}: {stats:?}"
        );
        assert!(
            stats.bytes
                <= crate::renderer::icons::TEXTURE_BYTE_BUDGET
                    + 4 * u64::from(crate::renderer::icons::MAX_ICON_SIDE)
                        * u64::from(crate::renderer::icons::MAX_ICON_SIDE)
                        * 4,
            "frame {i}: {stats:?}"
        );
    }
    assert_eq!(renderer.target_size(), Some(last));
    assert!(renderer.stats().evictions > 0, "{:?}", renderer.stats());
}

#[test]
fn a_failing_glyph_prepare_still_bounds_the_text_cache() {
    let Some((device, queue)) = low_limit_device() else {
        return;
    };
    let format = TextureFormat::Rgba8Unorm;
    let texture = device.create_texture(&TextureDescriptor {
        label: None,
        size: Extent3d {
            width: 256,
            height: 256,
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
    let glyphs = ['漢', '字', '日', '本', '語', '文', '書', '頁'];
    let mut failures = 0;
    for frame in 0..glyphs.len() {
        let mut scene = Scene::default();
        for offset in 0..2usize {
            let ch = glyphs[(frame + offset) % glyphs.len()];
            scene.texts.push(TextPrimitive::new(
                Rect::new(0.0, 0.0, 220.0, 220.0),
                ch.to_string(),
                200.0,
                Color::rgb(220, 220, 220),
            ));
        }
        if renderer
            .render_scene(&device, &queue, &scene, &view, 256, 256)
            .is_err()
        {
            failures += 1;
        }
        assert!(
            renderer.text_cache_len() <= 2,
            "frame {frame}: {} shaped texts retained after a failed prepare",
            renderer.text_cache_len()
        );
    }
    assert!(failures > 0, "the tiny atlas must actually fail to prepare");
}

#[test]
fn prewarming_is_idempotent_and_spawns_one_thread() {
    for _ in 0..100 {
        crate::prewarm_fonts();
        crate::prewarm_headless_device();
    }
    assert_eq!(crate::fonts::prewarm_spawns(), 1);
    assert_eq!(crate::headless::prewarm_spawns(), 1);
}
